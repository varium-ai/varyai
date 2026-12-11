import { CopyButton } from "@/components/ui/copy-button";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { copyText } from "@/lib/clipboard";

export function CopyAgentSetupButton({
  labelKey = "common.copy",
  className,
  size,
  onCopied,
  onCopyFailed,
}: {
  labelKey?: "common.copy" | "onboarding.copyForAgent";
  className?: string;
  size?: "sm";
  onCopied: () => void;
  onCopyFailed: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Button
      asChild
      type="button"
      variant="outline"
      className={className}
      size={size}
    >
      <CopyButton
        onCopy={async () => {
          await copyText(t("onboarding.helpPrompt"));
          onCopied();
        }}
        onCopyError={onCopyFailed}
        iconSize={15}
      >
        {t(labelKey)}
      </CopyButton>
    </Button>
  );
}
