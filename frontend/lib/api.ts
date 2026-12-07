import type { LoginChallenge, MyTasks, Session, Task, TaskInput, TaskList, User } from "./types";

const baseUrl = (process.env.NEXT_PUBLIC_API_URL || "http://127.0.0.1:8080").replace(/\/$/, "");
export const devEmailEnabled = process.env.NEXT_PUBLIC_DEV_EMAIL === "true";
export const swaggerUrl = `${baseUrl}/swagger-ui/`;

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
  { body, token, signal }: { body?: object; token?: string; signal?: AbortSignal } = {},
): Promise<T> {
  const headers = new Headers();
  if (body) headers.set("Content-Type", "application/json");
  if (token) headers.set("Authorization", `Bearer ${token}`);

  const response = await fetch(baseUrl + path, {
    method: body ? "POST" : "GET",
    headers,
    body: body ? JSON.stringify(body) : undefined,
    signal,
    cache: "no-store",
  });
  const text = await response.text();
  if (!response.ok) {
    const error = response.headers.get("content-type")?.includes("application/json")
      ? JSON.parse(text).error
      : text;
    throw new ApiError(response.status, error || `Request failed (${response.status})`);
  }
  return JSON.parse(text) as T;
}

export const api = {
  login: (email: string, password: string) =>
    request<LoginChallenge>("/auth/login", { body: { email, password } }),
  verify: (challenge: string, code: string) =>
    request<Session>("/auth/verify-2fa", { body: { login_challenge_id: challenge, code } }),
  emailCode: (challenge: string) =>
    request<{ code: string }>(`/dev/email-logs/latest?challenge_id=${encodeURIComponent(challenge)}`),
  tasks: (token: string, signal?: AbortSignal) =>
    request<TaskList>("/tasks", { token, signal }),
  assignees: (token: string, signal?: AbortSignal) =>
    request<User[]>("/tasks/assignees", { token, signal }),
  create: (token: string, body: TaskInput) => request<Task>("/tasks", { token, body }),
  assign: (token: string, task_ids: string[], assigned_to_id: string) =>
    request<TaskList>("/tasks/assign", { token, body: { task_ids, assigned_to_id } }),
  mine: (token: string, signal?: AbortSignal) =>
    request<MyTasks>("/tasks/view-my-tasks", { token, signal }),
};
