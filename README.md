# TaskFlow

TaskFlow is a Rust/Axum API and Next.js dashboard backed by PostgreSQL. Admins create and assign tasks. Staff sign in with two factors and see their own assignments with a cache HIT/MISS indicator.

## Start in GitHub Codespaces before a demo

Run these commands in separate terminals from the repository root. First, make sure `backend/.env` has a valid `DATABASE_URL` and two distinct secrets (`JWT_SECRET` and `OTP_SECRET`). Install frontend dependencies with `cd frontend && npm ci` if this is the first run.

**Terminal 1 — PostgreSQL**

```bash
docker compose up -d --wait postgres
```

**Terminal 2 — API** (leave running)

```bash
cd backend
FRONTEND_URL="https://${CODESPACE_NAME}-3000.${GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN}" cargo run
```

**Terminal 3 — frontend** (leave running)

```bash
cd frontend
NEXT_PUBLIC_DEV_EMAIL=true TASKFLOW_API_URL=http://127.0.0.1:8080 npm run dev
```

**Terminal 4 — health check and demo accounts**

```bash
curl -fsS http://127.0.0.1:8080/health
curl -fsS -X POST http://127.0.0.1:8080/seed/users
```

Open the forwarded **port 3000** URL. The API command sets `FRONTEND_URL` to the exact browser origin, without a trailing slash. An origin mismatch causes `403 Untrusted request origin` on browser writes. The frontend command routes API requests to the local backend and enables the development verification-code button. The development account credentials are listed in the table below.

## Start on Windows with PowerShell

Install stable Rust, a Windows C linker, and Node.js 20.9 or newer. Visual Studio Build Tools with the C++ workload supplies the default MSVC linker. Set up the local configuration from the repository root.

```powershell
if (!(Test-Path .\backend\.env) -or (Get-Item .\backend\.env -Force).Length -eq 0) {
    $taskFlowRng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    $taskFlowBytes = New-Object byte[] 32
    $taskFlowRng.GetBytes($taskFlowBytes)
    $taskFlowJwt = [Convert]::ToBase64String($taskFlowBytes)
    $taskFlowRng.GetBytes($taskFlowBytes)
    $taskFlowOtp = [Convert]::ToBase64String($taskFlowBytes)
    $taskFlowRng.Dispose()
    $taskFlowConfig = Get-Content .\backend\.env.example -Raw
    $taskFlowConfig = $taskFlowConfig.Replace('replace_with_a_random_secret', $taskFlowJwt)
    $taskFlowConfig.Replace('replace_with_a_different_random_secret', $taskFlowOtp) |
        Set-Content -Encoding ascii .\backend\.env
}
if (!(Test-Path .\frontend\.env.local)) {
    Copy-Item .\frontend\.env.example .\frontend\.env.local
}
```

With Docker Desktop running Linux containers, start PostgreSQL and the API in one PowerShell terminal at the repository root. For local PostgreSQL or a missing MSVC linker, use the [Windows fallback](#windows-startup-fallback).

```powershell
docker compose up -d --wait postgres
.\scripts\start-api.ps1
```

The API applies pending SQLx migrations from `backend/migrations` before it starts listening. PostgreSQL listens on `127.0.0.1:5433` and the API on `127.0.0.1:8080`. Keep the API terminal open.

Start the frontend in a second terminal at the repository root.

```powershell
Set-Location .\frontend
npm.cmd ci
npm.cmd run dev
```

Open [TaskFlow](http://localhost:3000). Seed the development accounts and check health from a third terminal.

```powershell
Invoke-RestMethod -Method Post -Uri http://127.0.0.1:8080/seed/users
Invoke-RestMethod -Uri http://127.0.0.1:8080/health
```

| Role | Email | Development password |
| --- | --- | --- |
| Admin | `admin@example.com` | `Admin@123` |
| Staff | `jamesbond@example.com` | `James@123` |

These are public development fixtures. See the [user manual](USER_MANUAL.md) for the dashboard and Swagger walkthrough.

### Windows startup fallback

If Docker reports a missing `dockerDesktopLinuxEngine` pipe, check `docker desktop status`. When the Linux engine is unavailable, start an installed PostgreSQL server and create a dedicated TaskFlow database. Pass its connection URL to the API launcher.

```powershell
$taskFlowDb = 'postgres://taskflow:your_password@127.0.0.1:5432/taskflow'
.\scripts\start-api.ps1 -DatabaseUrl $taskFlowDb
```

If Rust reports a missing `link.exe`, use a PowerShell terminal configured for Visual Studio C++ Build Tools, or install the Rust GNU toolchain and use a MinGW-w64 GCC distribution such as w64devkit. Point `-GnuBin` to the directory containing `gcc.exe`.

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
.\scripts\start-api.ps1 -DatabaseUrl $taskFlowDb -GnuBin 'C:\tools\w64devkit\bin'
```

Set the URL, database credentials, and GCC path to match your machine. Either option can be used on its own, so omit `-DatabaseUrl` when using the database configured in `backend/.env`. The frontend, API, and Swagger URLs above still apply.

## API

[Swagger UI](http://localhost:3000/swagger-ui/) serves the development [OpenAPI document](http://localhost:3000/api-docs/openapi.json) through the same Next.js rewrites as the dashboard. Next.js reads `TASKFLOW_API_URL` for the upstream API and also supports the earlier `NEXT_PUBLIC_API_URL` setting. Set the backend’s `FRONTEND_URL` to the exact browser origin, including the scheme and any non-default port. Use HTTPS for production cookies.

Command-line clients send JSON to the Axum API without an `Origin` header and use `Authorization: Bearer <access_token>` for protected requests. Browser requests use the session cookie and require the exact configured `Origin` for writes.

| Method and path | Access | Request and success response |
| --- | --- | --- |
| `GET /health` | Public | `200` with API/database status. `503` if the database is unavailable. |
| `POST /seed/users` | Development | No body. Returns both development users with stable IDs. |
| `POST /auth/login` | Public | `{"email":"…","password":"…"}`. Returns a challenge UUID and 300-second lifetime. |
| `GET /dev/email-logs/latest` | Development | Pass `?challenge_id=<uuid>` for that challenge or omit it for the newest active email. |
| `POST /auth/verify-2fa` | Public | `{"login_challenge_id":"…","code":"012345"}`. Sets a one-hour browser cookie and returns the user and expiry. Originless CLI clients receive the existing Bearer token response. |
| `GET /auth/me` | Authenticated | Returns the current user and JWT expiry as Unix seconds. |
| `POST /auth/logout` | Public | Clears the browser session cookie and returns `204`. |
| `POST /tasks` | Admin | `{"title":"Review the briefing","description":"","priority":"medium"}`. Only title is required. Returns the created task with `201`. |
| `GET /tasks` | Admin | Returns `{"tasks":[…]}` ordered by creation time and ID. |
| `GET /tasks/assignees` | Admin | Returns staff IDs, names, roles, and emails in an array. |
| `POST /tasks/assign` | Admin | `{"task_ids":["<uuid>"],"assigned_to_id":"<staff uuid>"}`. Returns the assigned tasks. Batches accept 1–100 unique IDs. |
| `POST /tasks/delete` | Admin | `{"task_ids":["<uuid>"]}`. Deletes 1–100 existing tasks atomically, returns `{"deleted":1}`, and invalidates affected staff task caches. |
| `POST /tasks/import` | Admin | Raw UTF-8 CSV body (`text/csv`), up to 1,048,576 bytes and 200 data records. Returns `201` with `{"imported": 2}` for a two-task import. |
| `GET /tasks/view-my-tasks` | Authenticated | Returns the caller’s assignments and `cache.hit` and `cache.ttl_seconds`. |

The API uses `400` for validation failures, `401` for invalid credentials, OTPs, or tokens, `403` for role restrictions, `404` for unknown tasks, assignees, or unavailable development routes, `422` for incorrect JSON field types, `413` for oversized uploads, and `429` after five incorrect OTP attempts or when password verification capacity is busy. API validation errors use `{"error":"…"}`.

## Validate

Follow [Testing.md](Testing.md) for the isolated database setup, check commands, and HTTP workflow. See [Design.md](Design.md) for system design and operating limits and [AI_USAGE.md](AI_USAGE.md) for the contribution record.

## Captured James Bond response

The response below is from the final `GET /tasks/view-my-tasks` call in the PowerShell validation. The workflow moved one task to another staff user and back, then checked the restored three-task list on a cache HIT.

```json
{
  "tasks": [
    {
      "id": "e1925f75-ff94-43b3-a6d9-ef0f30ed60fb",
      "title": "Review the briefing",
      "description": "Created by the PowerShell assessment workflow.",
      "status": "todo",
      "priority": "medium",
      "created_by_id": "47f6dda7-d5c0-4bcf-8807-4fcadfa7b342",
      "assigned_to_id": "7d9f287d-cfed-426c-8227-161979954a25",
      "assigned_to": "James Bond",
      "created_at": "2026-12-07T04:48:32.190195Z",
      "updated_at": "2026-12-07T04:48:39.814505Z"
    },
    {
      "id": "21d3b51c-01f9-4b64-905b-80070dd8b520",
      "title": "Confirm the handoff",
      "description": "Created by the PowerShell assessment workflow.",
      "status": "todo",
      "priority": "medium",
      "created_by_id": "47f6dda7-d5c0-4bcf-8807-4fcadfa7b342",
      "assigned_to_id": "7d9f287d-cfed-426c-8227-161979954a25",
      "assigned_to": "James Bond",
      "created_at": "2026-12-07T04:48:32.492148Z",
      "updated_at": "2026-12-07T04:48:33.609969Z"
    },
    {
      "id": "68f7a258-1161-47a2-a9e7-025260147540",
      "title": "Check the audit trail",
      "description": "Created by the PowerShell assessment workflow.",
      "status": "todo",
      "priority": "medium",
      "created_by_id": "47f6dda7-d5c0-4bcf-8807-4fcadfa7b342",
      "assigned_to_id": "7d9f287d-cfed-426c-8227-161979954a25",
      "assigned_to": "James Bond",
      "created_at": "2026-12-07T04:48:32.863561Z",
      "updated_at": "2026-12-07T04:48:33.609996Z"
    }
  ],
  "cache": {
    "hit": true,
    "ttl_seconds": 30
  }
}
```

## Screenshots

- [Admin dashboard after assigning three tasks](screenshots/admin-dashboard.png)
- [Staff dashboard on mobile with cache HIT and HTTP 403](screenshots/staff-dashboard.png)
- [Swagger UI executing the live health check](screenshots/swagger-health.png)
