// Use a native disclosure for keyboard access and dismiss it when focus moves outside.
import { useEffect, useRef } from "react";
import type { ComponentProps, ReactNode } from "react";
import { Icon } from "../Icon";

export function ToolbarPopover({ label, icon, children, className, id, hidden }: {
  label: string;
  icon: ComponentProps<typeof Icon>["name"];
  children: ReactNode;
  className: string;
  id?: string;
  hidden?: boolean;
}) {
  const disclosure = useRef<HTMLDetailsElement>(null);
  const summary = useRef<HTMLElement>(null);

  useEffect(() => {
    function dismiss(event: PointerEvent | KeyboardEvent | FocusEvent) {
      const panel = disclosure.current;
      if (!panel?.open) return;
      if (event.type !== "keydown" && panel.contains(event.target as Node)) return;
      if (event instanceof KeyboardEvent) {
        if (event.key !== "Escape") return;
        if (panel.contains(document.activeElement)) summary.current?.focus();
      }
      panel.open = false;
    }
    document.addEventListener("focusin", dismiss);
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("keydown", dismiss);
    return () => {
      document.removeEventListener("focusin", dismiss);
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("keydown", dismiss);
    };
  }, []);

  return <details ref={disclosure} id={id} className={`toolbar-popover ${className}`} hidden={hidden}>
    <summary ref={summary} title={label} aria-label={label}><Icon name={icon} /><span>{label}</span></summary>
    <div className="popover-body">{children}</div>
  </details>;
}
