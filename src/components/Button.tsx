import type { ButtonHTMLAttributes } from "react";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  primary?: boolean;
}

export function Button({ primary = false, ...props }: ButtonProps) {
  const style = primary
    ? "bg-sky-600 font-medium text-white hover:bg-sky-500 disabled:bg-neutral-800 disabled:text-neutral-500"
    : "border border-neutral-700 bg-neutral-900 text-neutral-200 hover:bg-neutral-800 disabled:opacity-50";
  return (
    <button
      type="button"
      className={`shrink-0 rounded-md px-3 py-1.5 text-sm transition-colors disabled:cursor-not-allowed ${style}`}
      {...props}
    />
  );
}
