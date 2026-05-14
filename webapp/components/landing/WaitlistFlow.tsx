"use client";

import { useEffect, useState, type FormEvent } from "react";
import {
  ArrowRightIcon,
  CheckCircleIcon,
  CheckIcon,
  CopyIcon,
  EnvelopeSimpleIcon,
  LinkSimpleIcon,
} from "@phosphor-icons/react";

import type { WaitlistAck, WaitlistVerification } from "@/lib/api";
import { Leaderboard } from "./Leaderboard";

type Status = "idle" | "submitting" | "pending-verification" | "verified" | "error";

const SIGNUP_ENDPOINT = "/api/glitch/v1/waitlist";
const VERIFY_ENDPOINT = "/api/glitch/v1/waitlist/verify";

export type WaitlistUser = {
  email: string;
  priority?: number;
  amount_referred: number;
  referral_link?: string;
};

export function WaitlistFlow() {
  const [email, setEmail] = useState("");
  const [status, setStatus] = useState<Status>("idle");
  const [ack, setAck] = useState<WaitlistAck | null>(null);
  const [verification, setVerification] = useState<WaitlistVerification | null>(null);
  const [error, setError] = useState("");

  // Verification email link from getwaitlist comes back as
  // `https://glitch.trading/?waiter_uuid=<uuid>`. Look up the signup
  // server-side so we can render the personalized "you're on the list"
  // panel without the user re-entering their email.
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const uuid = params.get("waiter_uuid");
    if (!uuid) return;

    let cancelled = false;
    (async () => {
      try {
        const res = await fetch(`${VERIFY_ENDPOINT}?uuid=${encodeURIComponent(uuid)}`, {
          headers: { accept: "application/json" },
        });
        if (!res.ok) {
          if (!cancelled) {
            setStatus("error");
            setError(`couldn't verify (${res.status})`);
          }
          return;
        }
        const data = (await res.json()) as WaitlistVerification;
        if (cancelled) return;
        setVerification(data);
        setStatus("verified");
      } catch (err) {
        if (cancelled) return;
        setStatus("error");
        setError(err instanceof Error ? err.message : "network error");
      }
    })();

    return () => {
      cancelled = true;
    };
  }, []);

  async function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (!email) return;
    setStatus("submitting");
    setError("");

    try {
      const res = await fetch(SIGNUP_ENDPOINT, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email, source: "landing" }),
      });

      if (!res.ok) {
        const body = await res.json().catch(() => null);
        const message = body?.message ?? `request failed (${res.status})`;
        setStatus("error");
        setError(message);
        return;
      }

      const data = (await res.json()) as WaitlistAck;
      setAck(data);
      setStatus("pending-verification");
    } catch (err) {
      setStatus("error");
      setError(err instanceof Error ? err.message : "network error");
    }
  }

  if (status === "verified" && verification) {
    const user: WaitlistUser = {
      email: "",
      priority: verification.priority ?? undefined,
      amount_referred: verification.amount_referred,
      referral_link: verification.referral_link ?? undefined,
    };
    return (
      <div className="w-full flex flex-col items-center gap-8">
        <div className="w-full max-w-3xl">
          <LeaderboardHeader />
          <Leaderboard user={user} />
        </div>
        <VerifiedPanel verification={verification} />
      </div>
    );
  }

  if (status === "pending-verification" && ack) {
    const user: WaitlistUser = {
      email,
      priority: ack.priority ?? undefined,
      amount_referred: ack.amount_referred ?? 0,
      referral_link: ack.referral_link ?? undefined,
    };
    return (
      <div className="w-full flex flex-col items-center gap-8">
        <div className="w-full max-w-3xl">
          <LeaderboardHeader />
          <Leaderboard user={user} />
        </div>
        <PendingVerificationPanel email={email} />
      </div>
    );
  }

  return (
    <div className="w-full max-w-md flex flex-col items-stretch gap-2">
      <form
        onSubmit={onSubmit}
        className="flex items-stretch rounded-md border overflow-hidden"
        style={{ borderColor: "var(--color-border)", background: "var(--color-surface)" }}
      >
        <input
          type="email"
          required
          value={email}
          onChange={(e) => {
            setEmail(e.target.value);
            if (error) setError("");
          }}
          placeholder="you@somewhere.io"
          className="flex-1 px-4 py-3 text-sm bg-transparent outline-none"
          style={{ color: "var(--color-text)" }}
          aria-label="Email address"
        />
        <button
          type="submit"
          disabled={status === "submitting"}
          className="inline-flex items-center gap-2 px-4 py-3 text-xs uppercase tracking-wider font-medium disabled:opacity-50"
          style={{ background: "var(--color-accent)", color: "#001a06" }}
        >
          {status === "submitting" ? "joining…" : "join waitlist"}
          <ArrowRightIcon size={14} weight="bold" />
        </button>
      </form>
      {status === "error" && (
        <span className="text-xs text-left" style={{ color: "var(--color-danger)" }}>
          {error}
        </span>
      )}
    </div>
  );
}

function LeaderboardHeader() {
  return (
    <div className="flex items-center justify-between mb-3">
      <span
        className="text-[10px] uppercase tracking-[0.3em]"
        style={{ color: "var(--color-muted)" }}
      >
        refer · climb · win
      </span>
      <span
        className="text-[10px] uppercase tracking-wider"
        style={{ color: "var(--color-muted)" }}
      >
        live
      </span>
    </div>
  );
}

function PendingVerificationPanel({ email }: { email: string }) {
  return (
    <div
      className="w-full max-w-md rounded-md border p-5 flex flex-col items-stretch gap-3"
      style={{
        borderColor: "var(--color-border)",
        background: "var(--color-surface)",
      }}
    >
      <div className="flex items-center gap-2" style={{ color: "var(--color-text)" }}>
        <EnvelopeSimpleIcon size={18} weight="duotone" />
        <span className="text-sm uppercase tracking-wider font-medium">
          check your email
        </span>
      </div>
      <p className="text-xs leading-relaxed" style={{ color: "var(--color-muted)" }}>
        We sent a verification link to{" "}
        <span className="font-mono" style={{ color: "var(--color-text)" }}>
          {email}
        </span>
        . Click it to confirm your spot and unlock your referral link.
      </p>
    </div>
  );
}

function VerifiedPanel({ verification }: { verification: WaitlistVerification }) {
  return (
    <div
      className="w-full max-w-md rounded-md border p-5 flex flex-col items-stretch gap-4"
      style={{
        borderColor: "var(--color-accent)",
        background: "var(--color-accent-soft)",
      }}
    >
      <div className="flex items-center gap-2" style={{ color: "var(--color-accent)" }}>
        <CheckCircleIcon size={18} weight="fill" />
        <span className="text-sm uppercase tracking-wider font-medium">
          you&rsquo;re on the list
        </span>
      </div>

      {verification.priority != null && (
        <div className="flex items-center justify-between text-xs">
          <span className="uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
            position
          </span>
          <span className="tabular-nums font-mono" style={{ color: "var(--color-text)" }}>
            #{verification.priority.toLocaleString()}
          </span>
        </div>
      )}

      {verification.referral_link && (
        <div className="flex flex-col gap-1">
          <div
            className="flex items-center gap-1 text-[10px] uppercase tracking-wider"
            style={{ color: "var(--color-muted)" }}
          >
            <LinkSimpleIcon size={10} /> your referral link
          </div>
          <ReferralBox link={verification.referral_link} />
          <p className="text-[10px]" style={{ color: "var(--color-muted)" }}>
            share to climb the leaderboard.
          </p>
        </div>
      )}
    </div>
  );
}

function ReferralBox({ link }: { link: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div
      className="flex items-stretch rounded border overflow-hidden text-xs"
      style={{ borderColor: "var(--color-border)", background: "var(--color-surface)" }}
    >
      <input
        readOnly
        value={link}
        className="flex-1 px-3 py-2 bg-transparent outline-none font-mono truncate"
        style={{ color: "var(--color-text)" }}
        onFocus={(e) => e.currentTarget.select()}
      />
      <button
        type="button"
        onClick={async () => {
          await navigator.clipboard.writeText(link);
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        }}
        className="inline-flex items-center gap-1 px-3 text-[10px] uppercase tracking-wider"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
      >
        {copied ? <CheckIcon size={12} /> : <CopyIcon size={12} />}
        {copied ? "copied" : "copy"}
      </button>
    </div>
  );
}
