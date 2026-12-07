"use client";

import { useEffect, useState } from "react";
import { AdminDashboard } from "../components/admin-dashboard";
import { Notice } from "../components/notice";
import { SignIn } from "../components/sign-in";
import { StaffDashboard } from "../components/staff-dashboard";
import { devEmailEnabled, swaggerUrl } from "../lib/api";
import type { Session } from "../lib/types";

export default function Home() {
  const [session, setSession] = useState<Session>();
  const [expired, setExpired] = useState(false);

  useEffect(() => {
    if (!session) return;
    const timer = window.setTimeout(() => {
      setSession(undefined);
      setExpired(true);
    }, session.expires_in * 1000);
    return () => window.clearTimeout(timer);
  }, [session]);

  return (
    <>
      <header className="site-header">
        <div className="shell header-content">
          <span className="brand"><span aria-hidden="true" className="brand-mark">✓</span> TaskFlow</span>
          <div className="actions">
            {devEmailEnabled && <a href={swaggerUrl} target="_blank" rel="noreferrer">API docs ↗</a>}
            {session && (
              <>
                <span className="account">{session.user.full_name}</span>
                <button className="secondary compact" type="button" onClick={() => setSession(undefined)}>Sign out</button>
              </>
            )}
          </div>
        </div>
      </header>
      <main className="shell">
        {session ? (
          session.user.role === "admin"
            ? <AdminDashboard token={session.access_token} />
            : <StaffDashboard token={session.access_token} />
        ) : (
          <div className="sign-in-frame">
            {expired && <Notice error message="Your session expired. Sign in again to continue." />}
            <SignIn onSignIn={(nextSession) => {
              setExpired(false);
              setSession(nextSession);
            }} />
          </div>
        )}
      </main>
    </>
  );
}
