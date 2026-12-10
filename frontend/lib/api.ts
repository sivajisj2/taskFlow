import type { LoginChallenge, MyTasks, Session, Task, TaskInput, TaskList, User } from "./types";

export const devEmailEnabled = process.env.NEXT_PUBLIC_DEV_EMAIL === "true";
export const swaggerUrl = "/swagger-ui/";
export const sessionEndedEvent = "taskflow:session-ended";

export class ApiError extends Error {
  constructor(public readonly status: number, message: string) {
    super(message);
  }
}

export function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : "Something went wrong.";
}

async function request<T>(
  path: string,
  { body, file, method = "GET", signal }: {
    body?: object; file?: File; method?: "GET" | "POST"; signal?: AbortSignal;
  } = {},
): Promise<T> {
  const headers = new Headers();
  if (body) headers.set("Content-Type", "application/json");
  if (file) headers.set("Content-Type", "text/csv");
  const response = await fetch(path, {
    method: body || file ? "POST" : method,
    headers,
    body: file ?? (body ? JSON.stringify(body) : undefined),
    signal,
    credentials: "same-origin",
    cache: "no-store",
  });

  if (!response.ok) {
    if (response.status === 401 && path.startsWith("/tasks")) {
      window.dispatchEvent(new Event(sessionEndedEvent));
    }
    const data = await response.json().catch(() => null);
    throw new ApiError(response.status, data?.error || `Request failed (${response.status}).`);
  }
  return response.status === 204 ? undefined as T : response.json();
}

export const api = {
  login: (email: string, password: string) =>
    request<LoginChallenge>("/auth/login", { body: { email, password } }),
  verify: (challenge: string, code: string) =>
    request<Session>("/auth/verify-2fa", { body: { login_challenge_id: challenge, code } }),
  me: (signal?: AbortSignal) => request<Session>("/auth/me", { signal }),
  logout: () => request<void>("/auth/logout", { method: "POST" }),
  emailCode: (challenge: string) =>
    request<{ code: string }>(`/dev/email-logs/latest?challenge_id=${encodeURIComponent(challenge)}`),
  tasks: (signal?: AbortSignal) => request<TaskList>("/tasks", { signal }),
  assignees: (signal?: AbortSignal) => request<User[]>("/tasks/assignees", { signal }),
  create: (body: TaskInput) => request<Task>("/tasks", { body }),
  assign: (task_ids: string[], assigned_to_id: string) =>
    request<TaskList>("/tasks/assign", { body: { task_ids, assigned_to_id } }),
  deleteTasks: (task_ids: string[]) =>
    request<{ deleted: number }>("/tasks/delete", { body: { task_ids } }),
  mine: (signal?: AbortSignal) => request<MyTasks>("/tasks/view-my-tasks", { signal }),
  importTasks: (file: File) => request<{ imported: number }>("/tasks/import", { file }),
};
