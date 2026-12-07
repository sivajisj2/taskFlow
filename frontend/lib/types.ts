export type Role = "admin" | "staff";
export type Priority = "low" | "medium" | "high";
export type TaskStatus = "todo" | "in_progress" | "done";

export interface User {
  id: string;
  full_name: string;
  email: string;
  role: Role;
}

export interface LoginChallenge {
  login_challenge_id: string;
  expires_in: number;
}

export interface Session {
  access_token: string;
  expires_in: number;
  user: User;
}

export interface TaskInput {
  title: string;
  description: string;
  priority: Priority;
}

export interface Task extends TaskInput {
  id: string;
  status: TaskStatus;
  created_by_id: string;
  assigned_to_id: string | null;
  assigned_to: string | null;
  created_at: string;
  updated_at: string;
}

export interface TaskList {
  tasks: Task[];
}

export interface MyTasks extends TaskList {
  cache: { hit: boolean; ttl_seconds: number };
}
