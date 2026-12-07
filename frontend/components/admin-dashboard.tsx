"use client";

import { useEffect, useState, type FormEvent } from "react";
import { api, errorMessage } from "../lib/api";
import type { Task, TaskInput, User } from "../lib/types";
import { Notice } from "./notice";
import { TaskForm } from "./task-form";
import { TaskList } from "./task-list";

export function AdminDashboard({ token }: { token: string }) {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [staff, setStaff] = useState<User[]>([]);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [assignee, setAssignee] = useState("");
  const [pending, setPending] = useState<"load" | "create" | "assign" | null>("load");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const busy = pending !== null;

  useEffect(() => {
    const controller = new AbortController();
    void Promise.all([api.tasks(token, controller.signal), api.assignees(token, controller.signal)])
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
  }, [token]);

  async function refresh() {
    setPending("load");
    setError("");
    setNotice("");
    try {
      const [result, people] = await Promise.all([api.tasks(token), api.assignees(token)]);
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
      const saved = await api.create(token, task);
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
    setPending("assign");
    setError("");
    setNotice("");
    try {
      const result = await api.assign(token, [...selected], assignee);
      const updated = new Map(result.tasks.map((task) => [task.id, task]));
      setTasks((previous) => previous.map((task) => updated.get(task.id) ?? task));
      setSelected(new Set());
      const name = staff.find(({ id }) => id === assignee)?.full_name;
      setNotice(`Assigned ${result.tasks.length} ${result.tasks.length === 1 ? "task" : "tasks"} to ${name ?? "staff"}.`);
    } catch (error) {
      setError(errorMessage(error));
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
        </section>
        <section className="panel" aria-labelledby="all-tasks-heading" aria-busy={busy && pending === "load"}>
          <div className="section-heading">
            <h2 id="all-tasks-heading">All tasks</h2>
            <button type="button" className="secondary compact" onClick={refresh} disabled={busy}>Refresh</button>
          </div>
          {busy && pending === "load" && <p role="status">Loading tasks and staff…</p>}
          {!(busy && pending === "load") && (
            <TaskList tasks={tasks} selected={selected} onSelect={toggle} disabled={busy}
              emptyMessage="No tasks yet. Create a task to get started." />
          )}
          {tasks.length > 0 && (
            <form className="assignment" onSubmit={assign}>
              <label>Assign to
                <select value={assignee} onChange={(event) => setAssignee(event.target.value)} disabled={busy || !staff.length}>
                  {staff.length === 0 && <option value="">No staff available</option>}
                  {staff.map((person) => <option key={person.id} value={person.id}>{person.full_name}</option>)}
                </select>
              </label>
              <button type="submit" disabled={busy || !selected.size || selected.size > 100 || !assignee}>
                {busy && pending === "assign" ? "Assigning…" : `Assign selected (${selected.size})`}
              </button>
              {selected.size > 100 && <Notice error message="Select up to 100 tasks at a time." />}
            </form>
          )}
        </section>
      </div>
    </>
  );
}
