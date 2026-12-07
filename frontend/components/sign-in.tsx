"use client";

import { useState, type FormEvent } from "react";
import { api, devEmailEnabled, errorMessage } from "../lib/api";
import type { LoginChallenge, Session } from "../lib/types";
import { Notice } from "./notice";

export function SignIn({ onSignIn }: { onSignIn: (session: Session) => void }) {
  const [email, setEmail] = useState("");
  const [challenge, setChallenge] = useState<LoginChallenge>();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  async function signIn(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const password = String(new FormData(event.currentTarget).get("password"));
    setBusy(true);
    setError("");
    try {
      const result = await api.login(email, password);
      setChallenge(result);
      setNotice(`A verification code was issued. It expires in ${result.expires_in / 60} minutes.`);
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }

  async function verify(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!challenge) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      onSignIn(await api.verify(challenge.login_challenge_id, code));
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }

  async function readEmail() {
    if (!challenge) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const { code } = await api.emailCode(challenge.login_challenge_id);
      setCode(code);
      setNotice("Development code loaded.");
    } catch (error) {
      setError(errorMessage(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="panel sign-in" aria-labelledby="sign-in-heading">
      <h1 id="sign-in-heading">{challenge ? "Verify your sign-in" : "Sign in"}</h1>
      <p className="muted">{challenge ? email : "Enter your TaskFlow credentials."}</p>
      {challenge ? (
        <form key="verify" onSubmit={verify}>
          <label>Verification code
            <input value={code} onChange={(event) => setCode(event.target.value)} required
              inputMode="numeric" autoComplete="one-time-code" pattern="[0-9]{6}" maxLength={6} />
          </label>
          <button disabled={busy} type="submit">{busy ? "Working…" : "Verify and sign in"}</button>
          {devEmailEnabled && <button type="button" className="secondary" disabled={busy} onClick={readEmail}>
            Get development code
          </button>}
          <button type="button" className="quiet" disabled={busy} onClick={() => {
            setChallenge(undefined);
            setCode("");
            setNotice("");
            setError("");
          }}>Back to sign in</button>
        </form>
      ) : (
        <form key="login" onSubmit={signIn}>
          <label>Email address
            <input type="email" autoComplete="username" value={email} onChange={(event) => setEmail(event.target.value)}
              required maxLength={255} />
          </label>
          <label>Password
            <input type="password" name="password" autoComplete="current-password" required maxLength={1024} />
          </label>
          <button disabled={busy} type="submit">{busy ? "Signing in…" : "Continue"}</button>
        </form>
      )}
      <Notice message={error} error />
      <Notice message={notice} />
    </section>
  );
}
