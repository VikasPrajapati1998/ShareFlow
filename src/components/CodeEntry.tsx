import { useId, useState } from "react";
import type { AppError } from "../types";
import { CODE_LENGTH, sanitizeCode } from "../utils/code";
import { Heading } from "./Heading";
import { Message } from "./Message";

interface CodeEntryProps {
  /** When off, the sender cannot be found by itself and its address is required. */
  autoDiscovery: boolean;
  /** Opens the address field, for example after a sender was not found. */
  suggestAddress: boolean;
  error: AppError | null;
  busy: boolean;
  onConnect: (code: string, address: string | null) => void;
  onCancel: () => void;
}

/** Form for the six-digit code and, when needed, the sender's address. */
export function CodeEntry(props: CodeEntryProps) {
  const { autoDiscovery, suggestAddress, error, busy, onConnect, onCancel } = props;
  const [code, setCode] = useState("");
  const [address, setAddress] = useState("");
  const codeId = useId();
  const addressId = useId();
  const hintId = useId();

  const trimmed = address.trim();
  const ready = code.length === CODE_LENGTH && (autoDiscovery || trimmed !== "") && !busy;

  const addressField = (
    <div>
      <label htmlFor={addressId} className="font-semibold">
        Sender’s address
      </label>
      <p id={hintId} className="text-sm text-muted">
        The sender’s screen shows it below the code, for example 192.168.1.5:50123.
        {!autoDiscovery && " It is needed because automatic discovery is off in Settings."}
      </p>
      <input
        id={addressId}
        className="field mt-2"
        value={address}
        required={!autoDiscovery}
        aria-describedby={hintId}
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => setAddress(event.target.value)}
      />
    </div>
  );

  return (
    <form
      className="enter space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) onConnect(code, trimmed || null);
      }}
    >
      <div>
        <Heading>Receive</Heading>
        <p className="mt-1 text-muted">Enter the code shown on the sending device.</p>
      </div>
      {error && <Message tone="error">{error.message}</Message>}
      <div className="card space-y-5">
        <div>
          <label htmlFor={codeId} className="font-semibold">
            Six-digit code
          </label>
          <input
            id={codeId}
            autoFocus
            className="field mt-2 h-20 text-center text-[2.5rem] font-bold tracking-[0.3em] tabular-nums"
            inputMode="numeric"
            autoComplete="one-time-code"
            value={code}
            onChange={(event) => setCode(sanitizeCode(event.target.value))}
          />
        </div>
        {autoDiscovery ? (
          <details open={suggestAddress || undefined}>
            <summary className="w-fit rounded-md font-medium text-accent">
              Can’t find the sender?
            </summary>
            <div className="mt-3">{addressField}</div>
          </details>
        ) : (
          addressField
        )}
      </div>
      <div className="flex justify-end gap-2">
        <button type="button" className="btn btn-secondary" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="btn btn-primary px-6" disabled={!ready}>
          {busy ? "Connecting…" : "Connect"}
        </button>
      </div>
    </form>
  );
}
