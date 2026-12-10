"use client";

import { useEffect, useState, type FormEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { writeTaskCsv } from "../lib/task-csv";
import type { Task, TaskInput, User } from "../lib/types";
import { Notice } from "./notice";
import { TaskForm } from "./task-form";
import { TaskList } from "./task-list";

export function AdminDashboard() {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [staff, setStaff] = useState<User[]>([]);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [assignee, setAssignee] = useState("");
  const [pending, setPending] = useState<"load" | "create" | "assign" | "import" | "delete" | null>("load");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const busy = pending !== null;
  const visibleTasks = tasks;
  const selectedTasks = visibleTasks.filter(({ id }) => selected.has(id));
  const selectionCount = selectedTasks.length;
  const allSelected = visibleTasks.length > 0 && selectionCount === visibleTasks.length;


  useEffect(() => {
    const controller = new AbortController();
    void Promise.all([api.tasks(controller.signal), api.assignees(controller.signal)])
      .then(([result, people]) => {
        setTasks(result.tasks);
        setStaff(people);
        setAssignee(people[0]?.id ?? "");
      })
      .catch((error) => {
        if (!controller.signal.aborted) setError(errorMessage(error));
      })
      .finally(() => {
        if (!controller.signal.aborted) setPending(null);
      });
    return () => controller.abort();
  }, []);

  async function refresh() {
    setPending("load");
    setError("");
    setNotice("");
    try {
      const [result, people] = await Promise.all([api.tasks(), api.assignees()]);
      setTasks(result.tasks);
      setStaff(people);
      setSelected(new Set());
      setAssignee((current) => people.some(({ id }) => id === current) ? current : people[0]?.id ?? "");
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setPending(null);
    }
  }

  async function create(task: TaskInput) {
    setPending("create");
    setError("");
    setNotice("");
    try {
      const saved = await api.create(task);
      setTasks((previous) => [...previous, saved]);
      setNotice("Task created.");
      return true;
    } catch (error) {
      setError(errorMessage(error));
      return false;
    } finally {
      setPending(null);
    }
  }

  async function assign(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || !selectionCount || selectionCount > 100 || !assignee) return;
    setPending("assign");
    setError("");
    setNotice("");
    try {
      const result = await api.assign(selectedTasks.map(({ id }) => id), assignee);
      const updated = new Map(result.tasks.map((task) => [task.id, task]));
      setTasks((previous) => previous.map((task) => updated.get(task.id) ?? task));
      setSelected(new Set());
      const name = staff.find(({ id }) => id === assignee)?.full_name;
      setNotice(`Assigned ${result.tasks.length} ${result.tasks.length === 1 ? "task" : "tasks"} to ${name ?? "staff"}.`);
      setTasks((await api.tasks()).tasks);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setPending(null);
    }
  }

  async function importTasks(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const form = event.currentTarget;
    const file = new FormData(form).get("csv");
    if (!(file instanceof File) || file.size === 0) {
      setError("Choose a CSV file with at least one data row.");
      return;
    }

    setPending("import");
    setError("");
    setNotice("");
    try {
      const { imported } = await api.importTasks(file);
      form.reset();
      setSelected(new Set());
      setNotice(`Imported ${imported} ${imported === 1 ? "task" : "tasks"}.`);
      setTasks((await api.tasks()).tasks);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setPending(null);
    }
  }

  function exportSelected() {
    if (busy || selectionCount === 0) return;
    const url = URL.createObjectURL(new Blob([writeTaskCsv(selectedTasks)], { type: "text/csv;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = "taskflow-selected.csv";
    link.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function deleteTasks(targets: Task[]) {
    if (busy || targets.length === 0 || targets.length > 100) return;
    const visibleIds = new Set(visibleTasks.map(({ id }) => id));
    const ids = targets.map(({ id }) => id).filter((id) => visibleIds.has(id));
    if (ids.length !== targets.length || new Set(ids).size !== ids.length) return;
    const message = targets.length === 1
      ? `Delete “${targets[0].title}”? This cannot be undone.`
      : `Delete ${targets.length} selected tasks? This cannot be undone.`;
    if (!window.confirm(message)) return;

    setPending("delete");
    setError("");
    setNotice("");
    try {
      const { deleted } = await api.deleteTasks(ids);
      setTasks((previous) => previous.filter((task) => !ids.includes(task.id)));
      setSelected(new Set());
      setNotice(`Deleted ${deleted} ${deleted === 1 ? "task" : "tasks"}.`);
      try {
        setTasks((await api.tasks()).tasks);
      } catch (refreshError) {
        setError(`Tasks were deleted, but the list could not refresh. ${errorMessage(refreshError)}`);
      }
    } catch (deleteError) {
      setError(errorMessage(deleteError));
    } finally {
      setPending(null);
    }
  }

  function toggle(id: string, checked: boolean) {
    setSelected((previous) => {
      const next = new Set(previous);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  return (
    <>
      <h1>Admin dashboard</h1>
      <Notice message={error} error />
      <Notice message={notice} />
      <div className="dashboard">
        <section className="panel" aria-labelledby="create-heading">
          <h2 id="create-heading">Create a task</h2>
          <TaskForm disabled={busy} creating={pending === "create"} onCreate={create} />
          <div className="csv-import">
            <h2>Import tasks</h2>
            <a className="secondary compact download-button" href="/task-import-sample.csv" download>Download CSV template</a>
            <form onSubmit={importTasks}>
              <label>CSV file (up to 1 MB and 200 rows)
                <input name="csv" type="file" accept=".csv,text/csv" required disabled={busy} />
              </label>
              <button type="submit" disabled={busy}>{pending === "import" ? "Importing…" : "Import CSV"}</button>
            </form>
          </div>
        </section>
        <section className="panel" aria-labelledby="all-tasks-heading" aria-busy={busy && pending === "load"}>
          <div className="section-heading">
            <h2 id="all-tasks-heading">All tasks</h2>
            <button type="button" className="secondary compact" onClick={refresh} disabled={busy}>Refresh</button>
          </div>
          {busy && pending === "load" && <p role="status">Loading tasks and staff…</p>}
          {pending !== "load" && visibleTasks.length > 0 && (
            <div className="actions selection">
              <label>
                <input type="checkbox" checked={allSelected} disabled={busy}
                  ref={(input) => {
                    if (input) input.indeterminate = selectionCount > 0 && !allSelected;
                  }}
                  onChange={(event) => setSelected(new Set(event.target.checked ? visibleTasks.map(({ id }) => id) : []))} />
                Select all visible tasks
              </label>
              <span role="status">{selectionCount} selected</span>
              <button className="secondary compact" type="button" disabled={busy || !selectionCount}
                onClick={() => setSelected(new Set())}>Clear selection</button>
              <button className="secondary compact" type="button" disabled={busy || !selectionCount}
                onClick={exportSelected}>Export selected</button>
              <button className="danger compact" type="button"
                disabled={busy || !selectionCount || selectionCount > 100}
                onClick={() => void deleteTasks(selectedTasks)}>
                {pending === "delete" ? "Deleting…" : `Delete selected (${selectionCount})`}
              </button>
            </div>
          )}
          {pending !== "load" && (
            <TaskList tasks={visibleTasks} selected={selected} onSelect={toggle}
              onDelete={(task) => void deleteTasks([task])} disabled={busy}
              emptyMessage="No tasks yet. Create a task to get started." />
          )}
          {pending !== "load" && visibleTasks.length > 0 && (
            <form className="assignment" onSubmit={assign}>
              <label>Assign to
                <select value={assignee} onChange={(event) => setAssignee(event.target.value)} disabled={busy || !staff.length}>
                  {staff.length === 0 && <option value="">No staff available</option>}
                  {staff.map((person) => <option key={person.id} value={person.id}>{person.full_name}</option>)}
                </select>
              </label>
              <button type="submit" disabled={busy || !selectionCount || selectionCount > 100 || !assignee}>
                {busy && pending === "assign" ? "Assigning…" : `Assign selected (${selectionCount})`}
              </button>
              {selectionCount > 100 && <Notice error message="Select up to 100 tasks at a time." />}
            </form>
          )}
        </section>
      </div>
    </>
  );
}
