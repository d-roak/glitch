"use client";

import { useState, type FormEvent } from "react";
import {
  ArrowRightIcon,
  CheckCircleIcon,
  CheckIcon,
  CopyIcon,
  LinkSimpleIcon,
} from "@phosphor-icons/react";

import type { WaitlistAck } from "@/lib/api";
import { Leaderboard } from "./Leaderboard";

type Status = "idle" | "submitting" | "done" | "error";

const ENDPOINT = "/api/glitch/v1/waitlist";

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
  const [error, setError] = useState("");

  async function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (!email) return;
    setStatus("submitting");
    setError("");

    try {
      const res = await fetch(ENDPOINT, {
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
      setStatus("done");
    } catch (err) {
      setStatus("error");
      setError(err instanceof Error ? err.message : "network error");
    }
  }

  if (status === "done" && ack) {
    const user: WaitlistUser = {
      email,
      priority: ack.priority ?? undefined,
      amount_referred: ack.amount_referred ?? 0,
      referral_link: ack.referral_link ?? undefined,
    };
    return (
      <div className="w-full flex flex-col items-center gap-8">
        <div className="w-full max-w-3xl">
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
          <Leaderboard user={user} />
        </div>
        <SuccessPanel ack={ack} />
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

function SuccessPanel({ ack }: { ack: WaitlistAck }) {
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

      {ack.priority != null && (
        <div className="flex items-center justify-between text-xs">
          <span className="uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
            position
          </span>
          <span className="tabular-nums font-mono" style={{ color: "var(--color-text)" }}>
            #{ack.priority.toLocaleString()}
          </span>
        </div>
      )}

      {ack.referral_link && (
        <div className="flex flex-col gap-1">
          <div
            className="flex items-center gap-1 text-[10px] uppercase tracking-wider"
            style={{ color: "var(--color-muted)" }}
          >
            <LinkSimpleIcon size={10} /> your referral link
          </div>
          <ReferralBox link={ack.referral_link} />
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
