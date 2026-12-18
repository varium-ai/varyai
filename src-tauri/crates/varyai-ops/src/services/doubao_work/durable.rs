//! Encrypted native history mappings, scoped to the official conversation identity.
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};
use varyai_backend::proxy::intent::checkpoint::{Context, Store as Cipher};

pub(super) struct Store {
    directory: PathBuf,
    cipher: Cipher,
    write: Mutex<()>,
}
impl Store {
    pub(super) fn open(directory: &Path) -> Result<Self, ()> {
        let cipher = Cipher::load_or_create(&directory.join("history.key")).map_err(|_| ())?;
        Ok(Self {
            directory: directory.into(),
            cipher,
            write: Mutex::new(()),
        })
    }
    fn context(&self, conversation: &str) -> Result<Context, ()> {
        if conversation.is_empty()
            || conversation.len() > 128
            || !conversation.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(());
        }
        Ok(Context {
            identity: format!("{:x}", Sha256::digest(conversation.as_bytes())),
            alias: "doubaowork".into(),
            destination: "native-visible-history-v1".into(),
        })
    }
    fn read(&self, conversation: &str) -> Result<BTreeMap<String, String>, ()> {
        let context = self.context(conversation)?;
        let path = self.directory.join(format!("{}.seal", context.identity));
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(_) => return Err(()),
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 256 * 1024 {
            return Err(());
        }
        let seal = std::fs::read_to_string(path).map_err(|_| ())?;
        let plaintext = self.cipher.open(&context, &seal).map_err(|_| ())?;
        serde_json::from_str(&plaintext).map_err(|_| ())
    }
    pub(super) fn merge(
        &self,
        conversation: &str,
        mappings: &[(String, String)],
    ) -> Result<(), ()> {
        let _guard = self.write.lock().map_err(|_| ())?;
        let mut known = self.read(conversation)?;
        for (token, raw) in mappings {
            if known.get(token).is_some_and(|value| value != raw) {
                return Err(());
            }
            known.insert(token.clone(), raw.clone());
        }
        let context = self.context(conversation)?;
        let plaintext = serde_json::to_string(&known).map_err(|_| ())?;
        let seal = self.cipher.seal(&context, &plaintext).map_err(|_| ())?;
        varyai_backend::config::atomic_write_private(
            &self.directory.join(format!("{}.seal", context.identity)),
            seal.as_bytes(),
        )
        .map_err(|_| ())
    }
    pub(super) fn restore(&self, conversation: &str, text: &str) -> Result<String, ()> {
        let known = self.read(conversation)?;
        let mut output = String::new();
        let mut end = 0;
        // Only exact complete references match; replacement text is never scanned again.
        while let Some(offset) = text[end..].find("rredact-") {
            let start = end + offset;
            output.push_str(&text[end..start]);
            if let Some((token, raw)) = known
                .iter()
                .find(|(token, _)| text[start..].starts_with(token.as_str()))
            {
                output.push_str(raw);
                end = start + token.len();
            } else {
                output.push_str("rredact-");
                end = start + 8;
            }
        }
        output.push_str(&text[end..]);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn doubao_durable_rejects_tampering_wrong_conversation_and_conflicting_tokens() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path()).unwrap();
        let token = "rredact-cn_phone-0123456789abcdef0123-ai".to_owned();
        store
            .merge("123", &[(token.clone(), "13800138000".into())])
            .unwrap();
        assert!(store
            .merge("123", &[(token.clone(), "13900139000".into())])
            .is_err());
        let source = directory
            .path()
            .join(format!("{}.seal", store.context("123").unwrap().identity));
        let target = directory
            .path()
            .join(format!("{}.seal", store.context("456").unwrap().identity));
        std::fs::copy(&source, &target).unwrap();
        assert!(store.restore("456", &token).is_err());
        let mut seal = std::fs::read(&source).unwrap();
        let last = seal.len() - 3;
        seal[last] ^= 1;
        std::fs::write(source, seal).unwrap();
        assert!(store.restore("123", &token).is_err());
        assert!(store.restore("../other", &token).is_err());
    }

    #[test]
    fn doubao_durable_mapping_survives_reopen_and_stays_conversation_bound() {
        let directory = tempfile::tempdir().unwrap();
        let mapping = [(
            "rredact-cn_phone-0123456789abcdef0123-ai".to_owned(),
            "13800138000".to_owned(),
        )];
        Store::open(directory.path())
            .unwrap()
            .merge("123", &mapping)
            .unwrap();
        let store = Store::open(directory.path()).unwrap();
        assert_eq!(
            store.restore("123", mapping[0].0.as_str()).unwrap(),
            "13800138000"
        );
        assert_eq!(
            store.restore("456", mapping[0].0.as_str()).unwrap(),
            mapping[0].0
        );
        for entry in std::fs::read_dir(directory.path()).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(11).any(|part| part == b"13800138000"));
        }
    }
}
