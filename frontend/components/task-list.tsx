import type { Task, TaskStatus } from "../lib/types";

const statusNames: Record<TaskStatus, string> = { todo: "To do", in_progress: "In progress", done: "Done" };

export function TaskList({ tasks, selected, onSelect, disabled = false, emptyMessage }: {
  tasks: Task[];
  selected?: ReadonlySet<string>;
  onSelect?: (id: string, checked: boolean) => void;
  disabled?: boolean;
  emptyMessage: string;
}) {
  if (!tasks.length) return <p className="empty">{emptyMessage}</p>;

  return (
    <ul className="task-list">
      {tasks.map((task) => (
        <li key={task.id} className="task-row">
          {onSelect && (
            <input type="checkbox" checked={selected?.has(task.id) ?? false}
              aria-label={`Select ${task.title}`} disabled={disabled}
              onChange={(event) => onSelect(task.id, event.target.checked)} />
          )}
          <div className="task-content">
            <h3>{task.title}</h3>
            {task.description && <p>{task.description}</p>}
            {onSelect && <p className="muted">{task.assigned_to ?? "Unassigned"}</p>}
          </div>
          <div className="task-meta">
            <span className="badge">{statusNames[task.status]}</span>
            <span className={`badge priority-${task.priority}`}>{task.priority}</span>
          </div>
        </li>
      ))}
    </ul>
  );
}
