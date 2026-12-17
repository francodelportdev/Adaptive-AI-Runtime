interface AlertProps {
  message: string;
  // Raw technical message, shown as is
  detail?: string | null;
}

export function Alert({ message, detail }: AlertProps) {
  return (
    <div role="alert" className="rounded-tile border border-danger/30 bg-danger/10 px-4 py-3 text-danger">
      <p>{message}</p>
      {detail && <p className="mt-1 font-mono text-xs break-words opacity-85">{detail}</p>}
    </div>
  );
}
