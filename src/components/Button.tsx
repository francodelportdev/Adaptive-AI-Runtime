import type { ButtonHTMLAttributes } from "react";

interface ButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className"> {
  primary?: boolean;
  danger?: boolean;
  large?: boolean;
}

export function Button({ primary = false, danger = false, large = false, ...props }: ButtonProps) {
  const color = primary
    ? "bg-accent font-semibold text-on-accent hover:bg-accent/85 disabled:bg-track disabled:text-muted"
    : danger
      ? "border border-danger/30 text-danger hover:bg-danger/10 disabled:opacity-50"
      : "border border-border-strong text-text hover:bg-active disabled:opacity-50";
  const size = large ? "px-4 py-2.5 font-medium" : "px-3 py-1.5";
  return (
    <button
      type="button"
      {...props}
      className={`inline-flex shrink-0 items-center justify-center gap-2 rounded-control text-ui transition-colors disabled:cursor-not-allowed ${size} ${color}`}
    />
  );
}
