import { type ReactNode, useEffect, useId, useState } from "react";
import { ClearHistoryButton } from "../components/ClearHistoryButton";
import { Heading } from "../components/Heading";
import { Logo } from "../components/Logo";
import { Message } from "../components/Message";
import { Switch } from "../components/Switch";
import { useAction } from "../hooks/useAction";
import type { SaveSettings } from "../hooks/useSettings";
import { useTransports } from "../hooks/useTransports";
import { pickDestination } from "../services/transferService";
import type {
  AppError,
  AppInfo,
  Settings,
  ThemePreference,
  TransportPreference,
  TransportStatus,
} from "../types";
import { formatBytes, MEGABYTE, osName, plural, transportName } from "../utils/format";

const EXPIRY_SECONDS = [60, 120, 300, 600, 900, 1800];
const THEMES: { value: ThemePreference; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

interface SettingsPageProps {
  settings: Settings;
  appInfo: AppInfo;
  onSave: SaveSettings;
}

/** All settings. Every change is saved at once. */
export function SettingsPage({ settings, appInfo, onSave }: SettingsPageProps) {
  const [error, setError] = useState<AppError | null>(null);
  const [saved, setSaved] = useState(false);
  const picker = useAction();
  const { transports, error: transportsError } = useTransports();
  const expiryId = useId();
  const hardMaxMb = Math.floor(appInfo.hardMaxBytes / MEGABYTE);

  const save = async (patch: Partial<Settings>) => {
    setSaved(false);
    const failure = await onSave(patch);
    setError(failure);
    setSaved(failure === null);
    return failure === null;
  };

  const changeFolder = () =>
    picker.run(async () => {
      const folder = await pickDestination(settings.downloadDir);
      if (folder) await save({ downloadDir: folder });
    });

  const expiryChoices = EXPIRY_SECONDS.includes(settings.codeExpirySeconds)
    ? EXPIRY_SECONDS
    : [...EXPIRY_SECONDS, settings.codeExpirySeconds].sort((a, b) => a - b);
  const failure = error ?? picker.error;

  return (
    <div className="enter space-y-4">
      <div className="flex items-baseline justify-between">
        <Heading>Settings</Heading>
        <span role="status" className="text-sm text-ok">
          {saved && "Saved"}
        </span>
      </div>
      {failure && (
        <div className="sticky top-2 z-10">
          <Message tone="error">The change was not saved. {failure.message}</Message>
        </div>
      )}

      <Section title="This device">
        <DraftField
          label="Device name"
          detail="Other devices see this name."
          value={settings.deviceName}
          validate={(value) => (value ? null : "Enter a name for this device.")}
          onCommit={(value) => save({ deviceName: value })}
        />
        <div className="py-3">
          <p className="font-medium">Download folder</p>
          <div className="mt-1 flex items-center gap-3">
            <span className="min-w-0 flex-1 text-sm break-all text-muted">
              {settings.downloadDir}
            </span>
            <button
              type="button"
              className="btn btn-secondary btn-small"
              aria-label="Change download folder"
              disabled={picker.busy}
              onClick={() => void changeFolder()}
            >
              Change
            </button>
          </div>
        </div>
        <RadioGroup
          legend="Theme"
          options={THEMES}
          value={settings.theme}
          onChange={(theme) => void save({ theme })}
        />
      </Section>

      <Section title="Transfers">
        <DraftField
          label="Maximum transfer size in MB"
          detail={`From 1 to ${hardMaxMb} (${formatBytes(appInfo.hardMaxBytes)}).`}
          numeric
          value={String(settings.maxTransferMb)}
          validate={(value) => {
            const size = Number(value);
            const valid = /^\d+$/.test(value) && size >= 1 && size <= hardMaxMb;
            return valid ? null : `Enter a whole number from 1 to ${hardMaxMb}.`;
          }}
          onCommit={(value) => save({ maxTransferMb: Number(value) })}
        />
        <div className="flex items-center justify-between gap-4 py-3">
          <label htmlFor={expiryId} className="font-medium">
            Share codes expire after
          </label>
          <select
            id={expiryId}
            className="field w-36"
            value={settings.codeExpirySeconds}
            onChange={(event) => void save({ codeExpirySeconds: Number(event.target.value) })}
          >
            {expiryChoices.map((seconds) => (
              <option key={seconds} value={seconds}>
                {seconds % 60 === 0
                  ? plural(seconds / 60, "minute")
                  : plural(seconds, "second")}
              </option>
            ))}
          </select>
        </div>
        <RadioGroup
          legend="Connection method"
          options={transportOptions(transports)}
          value={settings.preferredTransport}
          onChange={(preferredTransport) => void save({ preferredTransport })}
        />
        {transportsError && (
          <Message tone="error">
            The connection methods could not be checked. {transportsError.message}
          </Message>
        )}
        <Switch
          label="Automatic discovery"
          detail="Finds the sender by itself. When off, you enter the sender’s address."
          checked={settings.autoDiscovery}
          onChange={(autoDiscovery) => void save({ autoDiscovery })}
        />
        <Switch
          label="Notifications"
          detail="Tells you about requests and finished transfers."
          checked={settings.notifications}
          onChange={(notifications) => void save({ notifications })}
        />
      </Section>

      <Section title="History">
        <Switch
          label="Save history"
          detail="Keeps a list of transfers on this device only."
          checked={settings.saveHistory}
          onChange={(saveHistory) => void save({ saveHistory })}
        />
        <div className="py-3">
          <ClearHistoryButton />
        </div>
      </Section>

      <Section title="About">
        <div className="flex items-center gap-4 py-3">
          <Logo size={48} />
          <div>
            <p className="font-semibold">ShareFlow {appInfo.version}</p>
            <p className="text-sm text-muted">
              Running on {osName(appInfo.os)}. Files go directly from one device to the other,
              encrypted and without any cloud service.
            </p>
          </div>
        </div>
      </Section>
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section className="card py-3" aria-labelledby={id}>
      <h2 id={id} className="pt-1 text-sm font-semibold text-muted">
        {title}
      </h2>
      <div className="divide-y divide-line">{children}</div>
    </section>
  );
}

interface RadioOption<T> {
  value: T;
  label: string;
  detail?: string;
  disabled?: boolean;
}

function transportOptions(transports: TransportStatus[] | null): RadioOption<TransportPreference>[] {
  return [
    { value: "auto", label: "Automatic", detail: "Uses the best method that is available." },
    ...(transports ?? []).map(({ kind, available, detail }) => ({
      value: kind,
      label: transportName(kind),
      detail: available ? detail : `Unavailable. ${detail}`,
      disabled: !available,
    })),
  ];
}

interface RadioGroupProps<T> {
  legend: string;
  options: RadioOption<T>[];
  value: T;
  onChange: (value: T) => void;
}

function RadioGroup<T extends string>({ legend, options, value, onChange }: RadioGroupProps<T>) {
  const name = useId();
  return (
    <fieldset className="py-3">
      <legend className="float-left mb-1 w-full font-medium">{legend}</legend>
      <div className="clear-both flex flex-wrap gap-x-6 gap-y-2">
        {options.map((option) => (
          <label
            key={option.value}
            className={`flex items-start gap-2.5 ${option.detail ? "w-full" : ""}`}
          >
            <input
              type="radio"
              name={name}
              className="mt-1 size-4 accent-[var(--accent)]"
              checked={option.value === value}
              disabled={option.disabled}
              onChange={() => onChange(option.value)}
            />
            <span className={option.disabled ? "text-muted" : undefined}>
              {option.label}
              {option.detail && (
                <span className="block text-sm text-muted">{option.detail}</span>
              )}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

interface DraftFieldProps {
  label: string;
  detail: string;
  value: string;
  numeric?: boolean;
  /** Returns what is wrong with the value, or null. */
  validate: (value: string) => string | null;
  onCommit: (value: string) => Promise<boolean>;
}

/** A text setting that is saved when the user leaves the field or presses Enter. */
function DraftField({ label, detail, value, numeric, validate, onCommit }: DraftFieldProps) {
  const [draft, setDraft] = useState(value);
  const [problem, setProblem] = useState<string | null>(null);
  const id = useId();
  const detailId = useId();

  useEffect(() => setDraft(value), [value]);

  const commit = async () => {
    const next = draft.trim();
    const found = validate(next);
    setDraft(next);
    setProblem(found);
    if (found || next === value) return;
    // The backend may refuse the value or store it differently, so show what is really saved.
    if (!(await onCommit(next))) setDraft(value);
  };

  return (
    <form
      className="py-3"
      onSubmit={(event) => {
        event.preventDefault();
        void commit();
      }}
    >
      <label htmlFor={id} className="font-medium">
        {label}
      </label>
      <p id={detailId} className={`text-sm ${problem ? "text-danger" : "text-muted"}`}>
        {problem ?? detail}
      </p>
      <input
        id={id}
        className={`field mt-1.5 ${numeric ? "max-w-32" : ""}`}
        inputMode={numeric ? "numeric" : undefined}
        autoComplete="off"
        value={draft}
        aria-describedby={detailId}
        aria-invalid={problem !== null}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => void commit()}
      />
    </form>
  );
}
