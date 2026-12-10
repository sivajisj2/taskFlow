# TaskFlow design

## Structure

Axum registers routes and CORS in `backend/src/lib.rs`. The executable opens the SQLx pool, runs migrations, and starts Tokio’s HTTP server. Authentication, role extraction, tasks, seed data, and cache state have separate modules. The Next.js app uses reusable sign-in, dashboard, form, list, and feedback components. Its TypeScript API service shares typed request and response models.

```mermaid
flowchart LR
    Browser["Next.js dashboards"] --> API["Axum routes"]
    Swagger["Swagger UI in development"] --> API
    API --> Auth["Authentication and role checks"]
    API --> Tasks["Task handlers"]
    Auth --> DB[("PostgreSQL")]
    Tasks --> DB
    Tasks --> Cache["Per-user task cache"]
    Auth --> Mail["Development email mailbox"]
```

## Authentication and access

Repeated seeding preserves user IDs and passwords. Passwords are salted Argon2id hashes. Verification runs off the async executor with a concurrency limit and a dummy hash for unknown accounts. Seeding and the development mailbox are only available with `APP_ENV=development`.

Login generates a six-digit code with OS randomness. PostgreSQL stores an HMAC-SHA-256 digest keyed by a dedicated secret and bound to the challenge UUID, plus expiration and attempt counters. Verification locks the challenge row, rejects expired or consumed challenges, and commits invalid-attempt increments. Successful verification consumes the challenge before returning a one-hour HS256 JWT. The API checks the signature, issuer, audience, expiration, and current database role on protected calls.

## Assignment and cache

PostgreSQL enforces primary keys, foreign keys, unique emails, allowed roles, statuses and priorities, and OTP hash and attempt constraints. Assignment validates unique task IDs and a staff recipient. It locks the recipient and requested task rows, verifies that the full batch exists, updates in one transaction, and returns database-backed rows. Assigning an already-owned task preserves its update timestamp.

The cache stores task lists by authenticated user ID, including empty lists, for 30 seconds. Reads and assignment share a lock so a concurrent lookup cannot cache stale data after a write. Assignment evicts both the previous and target owners and keeps the lock through commit. The Admin list reads PostgreSQL directly. Creation adds an unassigned row, so personal lists remain current.

## Operating limits

The assessment runs as one API process. Multiple replicas would need shared invalidation or a shared cache. Assignment is the supported task update path. Non-development login requires a real email delivery service. The browser receives its JWT in a host-only HttpOnly cookie with SameSite=Lax, Path=/, and Secure outside development. The cookie lifetime follows the JWT expiry. The dashboard restores the session through `GET /auth/me`, and sign-out clears the browser cookie. Issued Bearer tokens expire on their original schedule. The API checks the current database role on protected requests and enforces the configured frontend origin on browser writes.
