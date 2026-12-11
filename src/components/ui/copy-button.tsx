import {
  forwardRef,
  useLayoutEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type ReactNode,
} from "react";
import { Check, Copy } from "lucide-react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import "./copy-button.css";

interface CopyButtonProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onClick"> {
  onCopy: () => void | Promise<unknown>;
  onCopyError?: (cause: unknown) => void;
  copyKey?: unknown;
  icon?: ReactNode;
  iconSize?: number;
}

export const CopyButton = forwardRef<HTMLButtonElement, CopyButtonProps>(
  function CopyButton(
    {
      onCopy,
      onCopyError,
      copyKey,
      icon,
      iconSize = 14,
      children,
      disabled,
      className,
      title,
      "aria-label": label,
      ...props
    },
    ref,
  ) {
    const { t } = useTranslation();
    const [copied, setCopied] = useState(false);
    const [pending, setPending] = useState(false);
    const generation = useRef(0);
    const timer = useRef<ReturnType<typeof setTimeout>>();
    const busy = useRef(false);
    useLayoutEffect(() => {
      generation.current += 1;
      busy.current = false;
      setPending(false);
      setCopied(false);
      clearTimeout(timer.current);
      return () => {
        generation.current += 1;
        clearTimeout(timer.current);
      };
    }, [copyKey]);
    async function copy() {
      if (busy.current || disabled) return;
      busy.current = true;
      setPending(true);
      const attempt = generation.current;
      try {
        await onCopy();
        if (attempt !== generation.current) return;
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), 2000);
      } catch (cause) {
        if (attempt === generation.current) {
          setCopied(false);
          clearTimeout(timer.current);
          onCopyError?.(cause);
        }
      } finally {
        if (attempt === generation.current) {
          busy.current = false;
          setPending(false);
        }
      }
    }
    return (
      <button
        {...props}
        ref={ref}
        type={props.type ?? "button"}
        disabled={disabled || pending}
        className={cn("copy-feedback", className)}
        data-copied={copied || undefined}
        aria-label={copied ? t("common.copied") : label}
        title={copied ? t("common.copied") : title}
        aria-busy={pending || undefined}
        onClick={() => void copy()}
      >
        {copied ? (
          <Check
            size={iconSize}
            className="copy-feedback-check"
            aria-hidden="true"
          />
        ) : (
          (icon ?? <Copy size={iconSize} aria-hidden="true" />)
        )}
        {children && <span>{copied ? t("common.copied") : children}</span>}
      </button>
    );
  },
);
