//! 项目 Profile 数据访问对象
//!
//! profiles 表存放全应用共享的项目实体（供应商/MCP/Skills/Prompt 快照），
//! payload 为原始 JSON 文本（按 app 分槽），解析在 service 层进行。
//! 各应用分组（scope）独立的 current 标记存放于 settings 表（key-value）。

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::params;

/// 每个 scope 的 current 标记 key = 前缀 + scope（如 current_profile_id_claude）
const CURRENT_PROFILE_ID_KEY_PREFIX: &str = "current_profile_id_";

/// Maximum number of characters allowed in a profile name on create or rename.
pub const MAX_PROFILE_NAME_LEN: usize = 20;

fn current_profile_key(scope: &str) -> String {
    format!("{CURRENT_PROFILE_ID_KEY_PREFIX}{scope}")
}

/// 项目 Profile 记录（全应用共享，无所属分组）
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// 原始 JSON 快照文本（ProfilePayload），解析在 service 层
    pub payload: String,
    pub sort_order: Option<i64>,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
}

impl Database {
    /// 获取所有项目（按 sort_order 优先、created_at 兜底排序）
    pub fn get_all_profiles(&self) -> Result<Vec<Profile>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, payload, sort_order, created_at, updated_at
                 FROM profiles
                 ORDER BY sort_order IS NULL, sort_order, created_at, id",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(Profile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    payload: row.get(2)?,
                    sort_order: row.get(3)?,
                    created_at: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row.map_err(|e| AppError::Database(e.to_string()))?);
        }
        Ok(profiles)
    }

    /// 获取单个项目
    pub fn get_profile(&self, id: &str) -> Result<Option<Profile>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, payload, sort_order, created_at, updated_at
                 FROM profiles WHERE id = ?1",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        match stmt.query_row(params![id], |row| {
            Ok(Profile {
                id: row.get(0)?,
                name: row.get(1)?,
                payload: row.get(2)?,
                sort_order: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        }) {
            Ok(profile) => Ok(Some(profile)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    /// 保存项目（插入或整行替换）
    pub fn save_profile(&self, profile: &Profile) -> Result<(), AppError> {
        let trimmed = profile.name.trim();
        let conn = lock_conn!(self.conn);
        let unchanged_name: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE id = ?1 AND name = ?2)",
                params![profile.id, trimmed],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if !unchanged_name && trimmed.chars().count() > MAX_PROFILE_NAME_LEN {
            return Err(AppError::Message("profiles.nameTooLong".into()));
        }
        let duplicate: bool = !unchanged_name
            && conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM profiles WHERE name = ?1 AND id <> ?2)",
                    params![trimmed, profile.id],
                    |row| row.get(0),
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
        if duplicate {
            return Err(AppError::Message("profiles.nameExists".into()));
        }
        conn.execute(
            "INSERT OR REPLACE INTO profiles
             (id, name, payload, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                profile.id,
                trimmed,
                profile.payload,
                profile.sort_order,
                profile.created_at,
                profile.updated_at,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 删除项目，返回是否实际删除了记录
    pub fn delete_profile(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = conn
            .execute("DELETE FROM profiles WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected > 0)
    }

    /// 读取某分组当前激活的项目 id（未使用项目时为 None）
    pub fn get_current_profile_id(&self, scope: &str) -> Result<Option<String>, AppError> {
        self.get_setting(&current_profile_key(scope))
    }

    /// 设置某分组当前激活的项目 id；None 表示"不使用项目"（删除 key）
    pub fn set_current_profile_id(&self, scope: &str, id: Option<&str>) -> Result<(), AppError> {
        let key = current_profile_key(scope);
        match id {
            Some(id) => self.set_setting(&key, id),
            None => {
                let conn = lock_conn!(self.conn);
                conn.execute("DELETE FROM settings WHERE key = ?1", params![key])
                    .map_err(|e| AppError::Database(e.to_string()))?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, name: &str, sort_order: Option<i64>) -> Profile {
        Profile {
            id: id.to_string(),
            name: name.to_string(),
            payload: r#"{"providers":{"claude":null,"codex":null}}"#.to_string(),
            sort_order,
            created_at: Some(1_000),
            updated_at: Some(1_000),
        }
    }

    #[test]
    fn test_profile_names_must_be_unique_for_create_and_rename() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_profile(&sample("a", "Work", None))?;
        db.save_profile(&sample("b", "Personal", None))?;
        let duplicate = db.save_profile(&sample("c", "  Work  ", None));
        assert!(
            matches!(duplicate, Err(AppError::Message(ref key)) if key == "profiles.nameExists")
        );
        assert!(db.get_profile("c")?.is_none());
        let rename = db.save_profile(&sample("b", "Work", None));
        assert!(matches!(rename, Err(AppError::Message(ref key)) if key == "profiles.nameExists"));
        assert_eq!(
            db.get_profile("b")?.map(|p| p.name),
            Some("Personal".into())
        );
        db.save_profile(&sample("a", "Work", None))?;
        db.save_profile(&sample("a", "Renamed", None))?;
        db.save_profile(&sample("c", "Work", None))?;
        Ok(())
    }

    #[test]
    fn test_existing_duplicate_profiles_can_still_refresh_or_be_renamed() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_profile(&sample("a", "Work", None))?;
        db.save_profile(&sample("b", "Personal", None))?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute("UPDATE profiles SET name = 'Work' WHERE id = 'b'", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        let mut refreshed = sample("b", "Work", None);
        refreshed.payload = "{}".into();
        db.save_profile(&refreshed)?;
        assert_eq!(db.get_profile("b")?.map(|p| p.payload), Some("{}".into()));
        refreshed.name = "Personal".into();
        db.save_profile(&refreshed)?;
        Ok(())
    }

    #[test]
    fn test_profile_crud_roundtrip() -> Result<(), AppError> {
        let db = Database::memory()?;

        db.save_profile(&sample("a", "Dev", Some(2)))?;
        db.save_profile(&sample("b", "Draw", Some(1)))?;
        db.save_profile(&sample("c", "Misc", None))?;

        // sort_order 优先，NULL 排最后
        let all = db.get_all_profiles()?;
        assert_eq!(
            all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );

        let got = db.get_profile("a")?.expect("profile a exists");
        assert_eq!(got.name, "Dev");
        assert!(got.payload.contains("providers"));

        // 整行替换更新
        let mut updated = sample("a", "Dev Renamed", Some(2));
        updated.updated_at = Some(2_000);
        db.save_profile(&updated)?;
        let got = db.get_profile("a")?.expect("profile a exists");
        assert_eq!(got.name, "Dev Renamed");
        assert_eq!(got.updated_at, Some(2_000));

        assert!(db.delete_profile("a")?);
        assert!(!db.delete_profile("a")?);
        assert!(db.get_profile("a")?.is_none());
        Ok(())
    }

    #[test]
    fn test_current_profile_id_is_scoped() -> Result<(), AppError> {
        let db = Database::memory()?;

        assert_eq!(db.get_current_profile_id("claude")?, None);
        assert_eq!(db.get_current_profile_id("codex")?, None);

        // 两个分组的标记互不影响
        db.set_current_profile_id("claude", Some("a"))?;
        db.set_current_profile_id("codex", Some("b"))?;
        assert_eq!(db.get_current_profile_id("claude")?, Some("a".to_string()));
        assert_eq!(db.get_current_profile_id("codex")?, Some("b".to_string()));

        db.set_current_profile_id("claude", None)?;
        assert_eq!(db.get_current_profile_id("claude")?, None);
        assert_eq!(db.get_current_profile_id("codex")?, Some("b".to_string()));

        // 重复清除应幂等
        db.set_current_profile_id("claude", None)?;
        assert_eq!(db.get_current_profile_id("claude")?, None);
        Ok(())
    }

    #[test]
    fn test_profile_name_length_limit_enforced_and_legacy_refresh_preserved() -> Result<(), AppError>
    {
        let db = Database::memory()?;

        let exact_ascii = "a".repeat(20);
        let exact_cjk = "配置方案".repeat(5);
        assert_eq!(exact_cjk.chars().count(), 20);
        db.save_profile(&sample("ascii-20", &format!("  {exact_ascii}  "), None))?;
        db.save_profile(&sample("cjk-20", &exact_cjk, None))?;
        assert_eq!(
            db.get_profile("ascii-20")?.map(|p| p.name),
            Some(exact_ascii)
        );
        assert_eq!(db.get_profile("cjk-20")?.map(|p| p.name), Some(exact_cjk));

        let too_long_ascii = "a".repeat(21);
        let too_long_cjk = format!("{}案", "配置方案".repeat(5));
        assert_eq!(too_long_cjk.chars().count(), 21);
        assert!(matches!(
            db.save_profile(&sample("ascii-21", &too_long_ascii, None)),
            Err(AppError::Message(ref key)) if key == "profiles.nameTooLong"
        ));
        assert!(matches!(
            db.save_profile(&sample("cjk-21", &too_long_cjk, None)),
            Err(AppError::Message(ref key)) if key == "profiles.nameTooLong"
        ));
        assert!(db.get_profile("ascii-21")?.is_none());
        assert!(matches!(
            db.save_profile(&sample("ascii-20", &too_long_cjk, None)),
            Err(AppError::Message(ref key)) if key == "profiles.nameTooLong"
        ));

        // Legacy >20-char profile can still be refreshed in place without renaming.
        let legacy_long = "legacy-profile-name-25chr";
        assert_eq!(legacy_long.chars().count(), 25);
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO profiles (id, name, payload, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, '{}', NULL, 1000, 1000)",
                params!["legacy", legacy_long],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        let mut refreshed = sample("legacy", legacy_long, None);
        refreshed.payload = r#"{"bundle":null}"#.into();
        db.save_profile(&refreshed)?;
        assert_eq!(
            db.get_profile("legacy")?.map(|p| p.payload),
            Some(r#"{"bundle":null}"#.into())
        );

        let another_long = "another-long-profile-name";
        assert!(matches!(
            db.save_profile(&sample("legacy", another_long, None)),
            Err(AppError::Message(ref key)) if key == "profiles.nameTooLong"
        ));
        db.save_profile(&sample("legacy", "Legacy Short", None))?;
        assert_eq!(
            db.get_profile("legacy")?.map(|p| p.name),
            Some("Legacy Short".into())
        );
        Ok(())
    }
}
