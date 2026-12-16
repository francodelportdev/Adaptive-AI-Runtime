interface HeadlineValueProps {
  value: string;
  suffix?: string;
}

export function HeadlineValue({ value, suffix }: HeadlineValueProps) {
  return (
    <p className="flex flex-wrap items-baseline gap-x-2.5">
      <span className="font-heading text-xl font-semibold break-words">{value}</span>
      {suffix && <span className="text-muted">{suffix}</span>}
    </p>
  );
}
