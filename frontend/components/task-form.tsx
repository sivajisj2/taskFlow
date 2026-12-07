import type { FormEvent } from "react";
import type { Priority, TaskInput } from "../lib/types";

export function TaskForm({ disabled, creating, onCreate }: {
  disabled: boolean;
  creating: boolean;
  onCreate: (task: TaskInput) => Promise<boolean>;
}) {
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    if (await onCreate({
      title: String(values.get("title")),
      description: String(values.get("description")),
      priority: values.get("priority") as Priority,
    })) form.reset();
  }

  return (
    <form onSubmit={submit}>
      <label>Title<input name="title" required maxLength={200} /></label>
      <label>Description <span className="muted">(optional)</span>
        <textarea name="description" rows={3} maxLength={2000} />
      </label>
      <label>Priority
        <select name="priority" defaultValue="medium">
          <option value="low">Low</option>
          <option value="medium">Medium</option>
          <option value="high">High</option>
        </select>
      </label>
      <button type="submit" disabled={disabled}>{creating ? "Creating…" : "Create task"}</button>
    </form>
  );
}
