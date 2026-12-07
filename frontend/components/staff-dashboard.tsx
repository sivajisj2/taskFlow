"use client";

import { useEffect, useState } from "react";
import { ApiError, api, errorMessage } from "../lib/api";
import type { MyTasks } from "../lib/types";
import { Notice } from "./notice";
import { TaskList } from "./task-list";

export function StaffDashboard({ token }: { token: string }) {
  const [result, setResult] = useState<MyTasks>();
  const [loading, setLoading] = useState(true);
  const [trying, setTrying] = useState(false);
  const [error, setError] = useState("");
  const [demo, setDemo] = useState<{ message: string; error: boolean }>();

  useEffect(() => {
    const controller = new AbortController();
    void api.mine(token, controller.signal)
      .then(setResult)
      .catch((error) => {
        if (!controller.signal.aborted) setError(errorMessage(error));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [token]);

  async function refresh() {
    setLoading(true);
    setError("");
    try {
      setResult(await api.mine(token));
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setLoading(false);
    }
  }

  async function tryCreate() {
    setTrying(true);
    setDemo(undefined);
    try {
      await api.create(token, { title: "Staff permission check", description: "", priority: "medium" });
      setDemo({ message: "The API unexpectedly allowed staff to create a task.", error: true });
    } catch (error) {
      setDemo(error instanceof ApiError && error.status === 403
        ? { message: `403 Forbidden · ${error.message}`, error: false }
        : { message: errorMessage(error), error: true });
    } finally {
      setTrying(false);
    }
  }

  return (
    <>
      <h1>Staff dashboard</h1>
      <section className="panel" aria-labelledby="my-tasks-heading" aria-busy={loading}>
        <div className="section-heading">
          <h2 id="my-tasks-heading">My assigned tasks</h2>
          <div className="actions">
            {result && <span role="status" className={`badge ${result.cache.hit ? "hit" : "miss"}`}
              title={`Cache TTL: ${result.cache.ttl_seconds} seconds`}>
              Cache {result.cache.hit ? "HIT" : "MISS"}
            </span>}
            <button className="secondary compact" type="button" onClick={refresh} disabled={loading}>Refresh</button>
          </div>
        </div>
        <Notice message={error} error />
        {loading && <p role="status">Loading assigned tasks…</p>}
        {result && <TaskList tasks={result.tasks} emptyMessage="You have no assigned tasks." />}
      </section>
      <section className="panel permission-check" aria-labelledby="permissions-heading">
        <h2 id="permissions-heading">Staff permissions</h2>
        <button type="button" className="secondary compact" onClick={tryCreate} disabled={trying}>
          {trying ? "Sending request…" : "Attempt to create a task"}
        </button>
        {demo && <Notice message={demo.message} error={demo.error} />}
      </section>
    </>
  );
}
