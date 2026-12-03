import { useId } from "react";
import { useTranslation } from "react-i18next";
import {
  ImeSafeInput,
  type ImeSafeInputProps,
} from "@/components/ui/ime-safe-input";
import {
  MAX_PROFILE_NAME_LENGTH,
  truncateProfileName,
} from "@/utils/profileErrors";

export function ProfileNameInput({
  value,
  "aria-describedby": description,
  ...props
}: ImeSafeInputProps) {
  const { t } = useTranslation();
  const countId = useId();
  return (
    <div className="relative min-w-0 flex-1">
      <ImeSafeInput
        {...props}
        value={value}
        normalize={truncateProfileName}
        className="pr-14"
        placeholder={t("profiles.namePlaceholder")}
        aria-label={t("profiles.name")}
        aria-describedby={description ? `${description} ${countId}` : countId}
      />
      <span
        id={countId}
        className="pointer-events-none absolute inset-y-0 right-3 flex select-none items-center text-xs tabular-nums text-muted-foreground"
      >
        {Array.from(value).length}/{MAX_PROFILE_NAME_LENGTH}
      </span>
    </div>
  );
}
