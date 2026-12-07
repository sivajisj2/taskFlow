# TaskFlow testing

## Backend checks on an isolated database

Start Compose from the repository root using `docker compose up -d --wait`. Run the checks in PowerShell from `backend`. The database URL below selects the PostgreSQL maintenance database. SQLx needs permission to create and drop databases, and gives each integration test its own migrated database.

```powershell
Set-Location .\backend
$env:DATABASE_URL = 'postgres://taskflow:taskflow_password@127.0.0.1:5433/postgres'
cargo fmt --check
cargo check
cargo clippy --all-targets -- -D warnings
cargo test
Remove-Item Env:DATABASE_URL
```

The automated tests cover the five-task workflow, idempotent seeding, database-backed responses, authentication and role restrictions, malformed and unknown IDs, and all-or-nothing assignment. They also check OTP format, hashed storage, failed-attempt limits, expiry, replay and concurrent submission. Cache checks cover TTL, first and second reads, isolation, concurrent reads and invalidation of both affected staff lists. The expiry test advances only the test challenge’s database timestamp.

## HTTP validation from PowerShell

From the repository root, create an empty validation database once for this run. Choose a new database name and use the matching `-ComposeDatabase` argument if the default name already exists.

```powershell
docker compose exec -T postgres createdb -U taskflow taskflow_validation
```

Start a separate API instance in a terminal at the repository root. Configure the backend per the [README](README.md) first.

```powershell
Set-Location .\backend
$env:DATABASE_URL = 'postgres://taskflow:taskflow_password@127.0.0.1:5433/taskflow_validation'
$env:SERVER_PORT = '18080'
$env:APP_ENV = 'development'
cargo run
```

Run the script in a second terminal at the repository root.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\validate.ps1 -ApiBaseUrl http://127.0.0.1:18080
```

The script requires zero existing tasks, creates exactly five, assigns three to James, and uses one extra staff fixture to verify reassignment. It checks HTTP statuses, authorization, cache isolation, MISS then HIT, invalidation for both owners, and restoration of James's three tasks. It prints his final response. Against native PostgreSQL, pass `-PsqlPath` and `-DatabaseUrl` for the same isolated database. Use `-ResponsePath` to save the response.

## Frontend checks

```powershell
Set-Location .\frontend
npm.cmd ci
npm.cmd run lint
npm.cmd run build
```

Use the [user manual](USER_MANUAL.md) to verify both sign-in flows in the browser, including development OTP retrieval, creation and bulk assignment by Admin, the Staff `403`, refresh and sign-out. To check Swagger, execute `GET /health` using **Try it out**.

## Executed results

| Check | Result |
| --- | --- |
| `cargo fmt --check`, `cargo check`, `cargo clippy --all-targets -- -D warnings` | Passed |
| `cargo test` | Passed, with one cache unit test and three PostgreSQL integration tests |
| `npm.cmd run lint`, `npm.cmd run build` | Passed |
| `npm.cmd audit --omit=dev` | Completed with zero reported vulnerabilities |
| `docker compose config --quiet` | Passed |
| `scripts/validate.ps1` over HTTP | Passed, including five tasks, three assignments, Staff `403`, MISS then HIT, and reassignment invalidation for both staff users |
| Edge with Playwright | Passed both login flows, Admin creation and assignment, Staff list and refresh, observed HTTP `403`, mobile layout, sign-out, and Swagger’s live health check |

The Windows host lacked the MSVC linker and a running Docker Desktop engine. The Rust checks used the Windows GNU toolchain and the live tests used a separate local PostgreSQL 17.10 cluster. The PowerShell and browser runs each used an empty database in that cluster. The default Docker Compose database was untouched. The actual final response and all three screenshots are linked in the [README](README.md).
