"use client";

import { useEffect, useState } from "react";
import { AdminDashboard } from "../components/admin-dashboard";
import { Notice } from "../components/notice";
import { SignIn } from "../components/sign-in";
import { StaffDashboard } from "../components/staff-dashboard";
import { api, ApiError, devEmailEnabled, errorMessage, sessionEndedEvent, swaggerUrl } from "../lib/api";
import type { Session } from "../lib/types";

export default function Home() {
  const [session, setSession] = useState<Session>();
  const [expired, setExpired] = useState(false);

  const [restore, setRestore] = useState<"loading" | "ready" | "failed">("loading");
  const [attempt, setAttempt] = useState(0);
  const [signingOut, setSigningOut] = useState(false);
  const [logoutError, setLogoutError] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    void api.me(controller.signal).then((current) => {
      if (controller.signal.aborted) return;
      setSession(current);
      setRestore("ready");
    }).catch((error) => {
      if (controller.signal.aborted) return;
      setRestore(error instanceof ApiError && error.status === 401 ? "ready" : "failed");
    });
    return () => controller.abort();
  }, [attempt]);

  useEffect(() => {
    function endSession() {
      setSession(undefined);
      setExpired(true);
      setLogoutError("");
    }

    window.addEventListener(sessionEndedEvent, endSession);
    return () => window.removeEventListener(sessionEndedEvent, endSession);
  }, []);

  async function signOut() {
    setSigningOut(true);
    setLogoutError("");
    try {
      await api.logout();
      setSession(undefined);
      setExpired(false);
    } catch (error) {
      setLogoutError(errorMessage(error));
    } finally {
      setSigningOut(false);
    }
  }

  useEffect(() => {
    if (!session) return;
    const timer = window.setTimeout(() => {
      setSession(undefined);
      setExpired(true);
    }, Math.max(0, session.expires_at * 1000 - Date.now()));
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
                <button className="secondary compact" type="button" disabled={signingOut} onClick={signOut}>{signingOut ? "Signing out…" : "Sign out"}</button>
              </>
            )}
          </div>
        </div>
      </header>
      <main className="shell">
        <Notice error message={logoutError} />
        {restore === "loading" ? (
          <p role="status">Checking your session…</p>
        ) : restore === "failed" ? (
          <div className="sign-in-frame">
            <Notice error message="Could not check your session. Please retry." />
            <button type="button" onClick={() => {
              setRestore("loading");
              setAttempt((previous) => previous + 1);
            }}>Retry</button>
          </div>
        ) : session ? (
          session.user.role === "admin"
            ? <AdminDashboard />
            : <StaffDashboard />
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
