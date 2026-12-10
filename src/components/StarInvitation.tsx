import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Loader2, Star, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { GITHUB_REPOSITORY_URL } from "@/config/brand";
import { settingsApi } from "@/lib/api/settings";

const INVITATION_STORAGE = "varyai:star-invitation:v1";
const COOLDOWN_MS = 72 * 60 * 60 * 1000;
const MAX_IMPRESSIONS = 2;

type InvitationState = {
  impressions: number;
  nextAt: number;
  starred: boolean;
};

const initialState: InvitationState = {
  impressions: 0,
  nextAt: 0,
  starred: false,
};

function readState(): InvitationState {
  try {
    const state = JSON.parse(
      localStorage.getItem(INVITATION_STORAGE) ?? "null",
    );
    if (
      Number.isInteger(state?.impressions) &&
      state.impressions >= 0 &&
      state.impressions <= MAX_IMPRESSIONS &&
      Number.isSafeInteger(state.nextAt) &&
      state.nextAt >= 0 &&
      typeof state.starred === "boolean"
    ) {
      return state;
    }
  } catch {
    // Storage may be unavailable in the current webview.
  }
  return initialState;
}

function workspaceAvailable() {
  return (
    document.visibilityState === "visible" &&
    document.hasFocus() &&
    !document.querySelector(
      '[role="dialog"]:not([data-state="closed"]), [role="alertdialog"]:not([data-state="closed"])',
    ) &&
    !document.activeElement?.matches(
      'input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]',
    )
  );
}

export function StarInvitation({ blocked }: { blocked: boolean }) {
  const { t } = useTranslation();
  const titleId = useId();
  const [visible, setVisible] = useState(false);
  const [mode, setMode] = useState<"cli" | "browser">("cli");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<"directFailed" | "browserFailed" | null>(
    null,
  );
  const [restoredState] = useState(readState);
  const state = useRef(restoredState);
  const activeImpression = useRef(false);
  const inFlight = useRef(false);
  const focusCheck = useRef<(() => void) | null>(null);

  function save(next: InvitationState) {
    state.current = next;
    try {
      localStorage.setItem(INVITATION_STORAGE, JSON.stringify(next));
    } catch {
      // Keep the current webview's state when storage is unavailable.
    }
  }

  useEffect(() => {
    if (blocked) {
      setVisible(false);
      return;
    }
    let disposed = false;
    let checking = false;
    let eligible = state.current.impressions > 0;
    let timer: ReturnType<typeof setTimeout> | undefined;

    function reconsider() {
      if (!workspaceAvailable()) {
        setVisible(false);
        return;
      }
      if (activeImpression.current) {
        setVisible(true);
        return;
      }
      const current = state.current;
      if (
        current.starred ||
        current.impressions >= MAX_IMPRESSIONS ||
        current.nextAt > Date.now() ||
        checking
      )
        return;

      function show() {
        if (disposed || !workspaceAvailable() || activeImpression.current)
          return;
        activeImpression.current = true;
        setMode("cli");
        save({
          ...state.current,
          impressions: state.current.impressions + 1,
          nextAt: Date.now() + COOLDOWN_MS,
        });
        setVisible(true);
      }
      if (eligible) {
        show();
        return;
      }
      checking = true;
      void invoke<boolean>("is_star_invitation_eligible")
        .then((result) => {
          eligible = result === true;
          if (eligible) show();
        })
        .catch(() => {})
        .finally(() => {
          checking = false;
        });
    }
    function scheduleCheck() {
      clearTimeout(timer);
      timer = setTimeout(reconsider, 0);
    }
    focusCheck.current = scheduleCheck;
    let available = workspaceAvailable();
    const observer = new MutationObserver(() => {
      const next = workspaceAvailable();
      if (next !== available) {
        available = next;
        scheduleCheck();
      }
    });
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["data-state"],
    });
    window.addEventListener("focus", reconsider);
    const onBlur = () => setVisible(false);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", reconsider);
    document.addEventListener("focusin", scheduleCheck);
    document.addEventListener("focusout", scheduleCheck);
    reconsider();
    return () => {
      disposed = true;
      clearTimeout(timer);
      observer.disconnect();
      window.removeEventListener("focus", reconsider);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", reconsider);
      document.removeEventListener("focusin", scheduleCheck);
      document.removeEventListener("focusout", scheduleCheck);
      focusCheck.current = null;
    };
  }, [blocked]);

  function dismiss(starred = false) {
    activeImpression.current = false;
    save({
      ...state.current,
      nextAt: starred ? 0 : Date.now() + COOLDOWN_MS,
      starred,
    });
    setError(null);
    setVisible(false);
    focusCheck.current?.();
  }

  async function handlePrimary() {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError(null);
    try {
      if (mode === "browser") {
        await settingsApi.openExternal(GITHUB_REPOSITORY_URL);
        dismiss();
        toast.success(t("starInvitation.opened"));
      } else if (await invoke<boolean>("star_varyai_repository")) {
        dismiss(true);
        toast.success(t("starInvitation.starred"));
      } else {
        setMode("browser");
        setError("directFailed");
      }
    } catch {
      if (mode === "cli") setMode("browser");
      setError(mode === "cli" ? "directFailed" : "browserFailed");
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  if (!visible || blocked) return null;
  const primary =
    mode === "cli"
      ? busy
        ? "starring"
        : "star"
      : busy
        ? "opening"
        : "openGitHub";

  return (
    <section
      aria-labelledby={titleId}
      aria-busy={busy || undefined}
      className="fixed bottom-10 right-4 z-30 w-[min(24rem,calc(100vw-2rem))] rounded-xl border bg-card p-4 text-card-foreground shadow-lg"
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented && !busy) {
          event.preventDefault();
          event.stopPropagation();
          dismiss();
        }
      }}
    >
      <div className="flex items-start gap-3">
        <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-amber-500/15 text-amber-700 dark:text-amber-300">
          <Star className="size-5" aria-hidden="true" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 id={titleId} className="text-sm font-semibold">
            {t("starInvitation.title")}
          </h2>
          <p className="mt-1 text-sm text-muted-foreground">
            {t("starInvitation.description")}
          </p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="-mr-1 -mt-1 size-8 shrink-0"
          aria-label={t("starInvitation.close")}
          title={t("starInvitation.close")}
          disabled={busy}
          onClick={() => dismiss()}
        >
          <X className="size-4" aria-hidden="true" />
        </Button>
      </div>
      {error && (
        <p role="status" className="mt-3 text-sm text-muted-foreground">
          {t(`starInvitation.${error}`)}
        </p>
      )}
      <div className="mt-4 flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={busy}
          onClick={() => dismiss()}
        >
          {t("starInvitation.later")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="gap-1.5 border-amber-500/45 bg-amber-500/10 text-amber-800 hover:bg-amber-500/20 dark:text-amber-200"
          disabled={busy}
          onClick={() => void handlePrimary()}
        >
          {busy ? (
            <Loader2 className="size-4 animate-spin" aria-hidden="true" />
          ) : mode === "browser" ? (
            <ArrowUpRight className="size-4" aria-hidden="true" />
          ) : (
            <Star className="size-4" aria-hidden="true" />
          )}
          {t(`starInvitation.${primary}`)}
        </Button>
      </div>
    </section>
  );
}
