import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { copyText } from "@/lib/clipboard";
import { CopyButton } from "@/components/ui/copy-button";
import {
  Popover,
  PopoverAnchor,
  PopoverContent,
} from "@/components/ui/popover";

export function SelectionCopyMenu({
  children,
  className = "contents",
}: {
  children: ReactNode;
  className?: string;
}) {
  const { t } = useTranslation();
  const root = useRef<HTMLDivElement>(null);
  const [selection, setSelection] = useState<{
    text: string;
  } | null>(null);
  const anchor = useRef({
    getBoundingClientRect: () => new DOMRect(),
  });
  return (
    <Popover
      open={!!selection}
      onOpenChange={(open) => !open && setSelection(null)}
    >
      <div
        ref={root}
        className={className}
        onContextMenu={(event) => {
          const selected = window.getSelection();
          const target = event.target;
          if (
            !(target instanceof Element) ||
            target.closest(
              "button, input, textarea, select, [contenteditable]",
            ) ||
            !selected ||
            selected.isCollapsed ||
            !selected.rangeCount ||
            !root.current?.contains(selected.anchorNode) ||
            !root.current.contains(selected.focusNode) ||
            !selected.toString().trim() ||
            !selected.getRangeAt(0).intersectsNode(target)
          ) {
            setSelection(null);
            return;
          }
          event.preventDefault();
          event.stopPropagation();
          const x = event.clientX;
          const y = event.clientY;
          anchor.current = {
            getBoundingClientRect: () => new DOMRect(x, y, 0, 0),
          };
          setSelection({ text: selected.toString() });
        }}
      >
        {children}
      </div>
      <PopoverAnchor virtualRef={anchor} />
      <PopoverContent
        aria-label={t("sessionHistory.copySelection")}
        className="p-1"
        sideOffset={2}
        onOpenAutoFocus={(event) => event.preventDefault()}
        onCloseAutoFocus={(event) => event.preventDefault()}
      >
        <CopyButton
          copyKey={selection}
          className="flex w-full items-center gap-2 rounded-sm px-3 py-2 text-sm hover:bg-accent focus-visible:bg-accent"
          onPointerDown={(event) => event.preventDefault()}
          onCopy={() => copyText(selection?.text ?? "")}
          onCopyError={() =>
            toast.error(t("sessionHistory.copySelectionFailed"))
          }
        >
          {t("sessionHistory.copySelection")}
        </CopyButton>
      </PopoverContent>
    </Popover>
  );
}
