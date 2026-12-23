import * as React from "react";
import { ArrowUp, AtSign, Slash, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface PromptInputProps {
  value: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
  onStop?: () => void;
  streaming?: boolean;
  disabled?: boolean;
  placeholder?: string;
  sendLabel?: string;
  stopLabel?: string;
  onOpenMentions?: () => void;
  onOpenSlash?: () => void;
  footerLeft?: React.ReactNode;
  footerRight?: React.ReactNode;
  className?: string;
}

export function PromptInput({
  value,
  onChange,
  onSubmit,
  onStop,
  streaming = false,
  disabled = false,
  placeholder = "Ask anything...",
  sendLabel = "Send",
  stopLabel = "Stop",
  onOpenMentions,
  onOpenSlash,
  footerLeft,
  footerRight,
  className,
}: PromptInputProps) {
  const textareaRef = React.useRef<HTMLTextAreaElement>(null);

  React.useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 160)}px`;
  }, [value]);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (!streaming && value.trim() && !disabled) {
        onSubmit();
      }
    }
  };

  return (
    <div
      className={cn(
        "flex flex-col rounded-xl border border-border bg-[var(--bg-surface)] transition-colors focus-within:border-emerald-500/45",
        className
      )}
    >
      <textarea
        ref={textareaRef}
        rows={1}
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={handleKeyDown}
        className="max-h-40 min-h-[42px] w-full resize-none bg-transparent px-3 pt-2.5 pb-1.5 text-xs leading-relaxed text-foreground placeholder:text-muted-foreground focus:outline-none disabled:opacity-50"
      />
      <div className="flex items-center justify-between gap-2 px-2 pb-2">
        <div className="flex items-center gap-1">
          {onOpenMentions && (
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              onClick={onOpenMentions}
              title="@ Context"
              className="text-muted-foreground hover:text-foreground"
            >
              <AtSign className="size-3.5" />
            </Button>
          )}
          {onOpenSlash && (
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              onClick={onOpenSlash}
              title="/ Commands"
              className="text-muted-foreground hover:text-foreground"
            >
              <Slash className="size-3.5" />
            </Button>
          )}
          {footerLeft}
        </div>
        <div className="flex items-center gap-1.5">
          {footerRight}
          {streaming ? (
            <Button
              type="button"
              size="icon-xs"
              variant="destructive"
              onClick={onStop}
              title={stopLabel}
              className="h-6 w-6 rounded-md"
            >
              <Square className="size-3 fill-current" />
            </Button>
          ) : (
            <Button
              type="button"
              size="icon-xs"
              disabled={disabled || !value.trim()}
              onClick={onSubmit}
              title={sendLabel}
              className="h-6 w-6 rounded-md bg-emerald-500 text-emerald-950 hover:bg-emerald-400 disabled:bg-muted disabled:text-muted-foreground"
            >
              <ArrowUp className="size-3.5" />
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
