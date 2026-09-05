import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog } from "../ui/Dialog";
import { Button } from "../ui/Button";
import {
  commands,
  events,
  type CuaAgentConfirmationRequired,
} from "@/bindings";

// Mirrors `CONFIRMATION_TIMEOUT` in `managers/cua_agent/manager.rs` — this is
// a client-side countdown only, purely so the user can see time is limited;
// the backend's own timeout is what actually enforces deny-on-timeout (see
// `CuaAgentManager::request_confirmation`'s doc comment). If the two ever
// drift apart, the backend's is the one that matters — this just needs to
// not resolve *later* than it, so the dialog never lingers open after the
// action has already been denied server-side.
const CONFIRMATION_TIMEOUT_MS = 120_000;
const TICK_MS = 250;

type PendingConfirmation = CuaAgentConfirmationRequired & {
  deadline: number;
};

const formatArguments = (value: unknown): string => {
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
};

/**
 * The frontend half of the confirmation-gate round trip
 * (`docs/CUA-INTEGRATION.md` §3): listens for `cua-agent-confirmation-required`,
 * shows what is about to happen, and resolves it via
 * `cua_agent_resolve_confirmation`. Mounted once, globally (see `App.tsx`),
 * since a destructive action can be proposed while the user is looking at
 * any settings page, not just this one.
 *
 * Deliberately not dismissible any other way than Approve/Deny: there is no
 * close button, Escape does nothing, and clicking the backdrop does nothing
 * — every exit path is an explicit, named choice, so nothing here can read
 * as an accidental approval. A countdown auto-denies if the user never
 * answers, matching the backend's own timeout-denies semantics (the backend
 * enforces this regardless; this is just so the UI doesn't sit open forever
 * showing a decision that was already made for the user).
 */
export const CuaAgentConfirmationDialog: React.FC = () => {
  const { t } = useTranslation();
  const [pending, setPending] = useState<PendingConfirmation | null>(null);
  const [remainingMs, setRemainingMs] = useState(CONFIRMATION_TIMEOUT_MS);
  const [autoDenied, setAutoDenied] = useState(false);
  const resolvingRef = useRef(false);

  useEffect(() => {
    let unlistenRequired: (() => void) | undefined;
    let unlistenFinished: (() => void) | undefined;
    (async () => {
      unlistenRequired = await events.cuaAgentConfirmationRequired.listen(
        (event) => {
          resolvingRef.current = false;
          setAutoDenied(false);
          setPending({
            ...event.payload,
            deadline: Date.now() + CONFIRMATION_TIMEOUT_MS,
          });
        },
      );
      // A run can finish (e.g. aborted) while a confirmation is still
      // showing — nothing left to confirm once the run itself is over.
      unlistenFinished = await events.cuaAgentRunFinished.listen((event) => {
        setPending((current) =>
          current && current.runId === event.payload.runId ? null : current,
        );
      });
    })();
    return () => {
      unlistenRequired?.();
      unlistenFinished?.();
    };
  }, []);

  useEffect(() => {
    if (!pending) {
      setRemainingMs(CONFIRMATION_TIMEOUT_MS);
      return;
    }

    const tick = () => {
      const remaining = pending.deadline - Date.now();
      setRemainingMs(Math.max(0, remaining));
      if (remaining <= 0 && !resolvingRef.current) {
        resolvingRef.current = true;
        // A no-op on the backend if it already timed out itself — see
        // `CuaAgentManager::resolve_confirmation`'s doc comment on why a
        // mismatched/late call is deliberately silent, not an error.
        commands
          .cuaAgentResolveConfirmation(pending.runId, pending.callId, false)
          .finally(() => {
            setAutoDenied(true);
          });
      }
    };

    tick();
    const interval = setInterval(tick, TICK_MS);
    return () => clearInterval(interval);
  }, [pending]);

  // Leave the "automatically denied" message on screen briefly rather than
  // yanking the dialog away the instant the deadline passes — the user
  // should get to actually read that their non-answer was a denial, not
  // just see the dialog vanish.
  useEffect(() => {
    if (!autoDenied) return;
    const timeout = setTimeout(() => setPending(null), 2500);
    return () => clearTimeout(timeout);
  }, [autoDenied]);

  if (!pending) {
    return null;
  }

  const handleDecision = async (approved: boolean) => {
    if (resolvingRef.current) return;
    resolvingRef.current = true;
    try {
      await commands.cuaAgentResolveConfirmation(
        pending.runId,
        pending.callId,
        approved,
      );
    } finally {
      setPending(null);
    }
  };

  const seconds = Math.ceil(remainingMs / 1000);

  return (
    <Dialog
      open={true}
      title={t("settings.computerUse.confirmation.title")}
      description={t("settings.computerUse.confirmation.description")}
      onOpenChange={() => {
        // Deliberately a no-op — see the component doc comment. There is no
        // dismiss gesture that isn't Approve or Deny.
      }}
      dismissible={false}
      closeOnBackdrop={false}
      showCloseButton={false}
      closeLabel={t("settings.computerUse.confirmation.closeLabel")}
      footer={
        <>
          <Button
            variant="secondary"
            onClick={() => handleDecision(false)}
            disabled={autoDenied}
          >
            {t("settings.computerUse.confirmation.deny")}
          </Button>
          <Button
            variant="danger"
            onClick={() => handleDecision(true)}
            disabled={autoDenied}
          >
            {t("settings.computerUse.confirmation.approve")}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-sm">
        <p className="font-medium text-text">
          {t("settings.computerUse.confirmation.tool", {
            tool: pending.toolName,
          })}
        </p>
        <p className="text-mid-gray">
          {t("settings.computerUse.confirmation.reason", {
            summary: pending.summary,
          })}
        </p>
        <div>
          <p className="mb-1 text-xs font-medium uppercase tracking-wide text-mid-gray">
            {t("settings.computerUse.confirmation.argumentsLabel")}
          </p>
          <pre className="max-h-40 overflow-auto rounded-md bg-mid-gray/10 p-2 text-xs">
            {formatArguments(pending.arguments)}
          </pre>
        </div>
        {autoDenied ? (
          <p className="font-medium text-warning">
            {t("settings.computerUse.confirmation.autoDenied")}
          </p>
        ) : (
          <p className="text-mid-gray">
            {t("settings.computerUse.confirmation.timeRemaining", { seconds })}
          </p>
        )}
      </div>
    </Dialog>
  );
};
