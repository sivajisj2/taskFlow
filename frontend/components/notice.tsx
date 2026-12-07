export function Notice({ message, error = false }: { message: string; error?: boolean }) {
  if (!message) return null;
  return <p className={error ? "notice error" : "notice"} role={error ? "alert" : "status"}>{message}</p>;
}
