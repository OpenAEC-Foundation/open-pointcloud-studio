import { useEffect, useState } from "react";
import { Button, Radio, TextArea, TextField } from "./controls";
import { Banner, Dialog } from "./feedback";

// Feedback to Open Feedback Studio (design 0.4, 04-componenten.md, Feedback,
// decision 11): the server stores the message and lets openaec-feedback[bot]
// open an issue in the app's repository. `app` is the id of the app in the
// catalogue of the OpenAEC Installer; Feedback Studio maps it to the repository.

export const FEEDBACK_ENDPOINT = "https://open-feedback-studio.pages.dev/api/feedback";
export const FEEDBACK_MESSAGE_MIN = 10;
export const FEEDBACK_MESSAGE_MAX = 5000;

export type FeedbackCategory = "general" | "bug" | "feature";

export interface FeedbackInput {
  category: FeedbackCategory;
  title: string;
  description: string;
  email?: string;
  fullName?: string;
}

/**
 * What went wrong: `validation` (400, the text says why), `rateLimited` (429),
 * `failed` (certainly not received; only then the GitHub form is offered) or
 * `uncertain` (no answer in time; it may have arrived).
 */
export class FeedbackError extends Error {
  constructor(readonly kind: "validation" | "rateLimited" | "failed" | "uncertain", message: string) {
    super(message);
    this.name = "FeedbackError";
  }
}

/** The first line is the issue title. */
export function composeFeedback(title: string, description: string): string {
  const t = title.trim().replace(/\s+/g, " ");
  const d = description.trim();
  return d ? `${t}\n\n${d}` : t;
}

/** Sends feedback; returns the issue the server opened, or null without one. */
export async function sendFeedback(app: string, input: FeedbackInput, appVersion?: string): Promise<string | null> {
  const body: Record<string, string> = { app, category: input.category, message: composeFeedback(input.title, input.description), website: "" };
  if (appVersion) body.appVersion = appVersion;
  if (input.email?.trim()) body.email = input.email.trim();
  if (input.fullName?.trim()) body.fullname = input.fullName.trim();
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 20_000);
  let response: Response;
  try {
    response = await fetch(FEEDBACK_ENDPOINT, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body), signal: controller.signal });
  } catch (error) {
    throw new FeedbackError(controller.signal.aborted ? "uncertain" : "failed", String(error));
  } finally {
    clearTimeout(timer);
  }
  const data = (await response.json().catch(() => ({}))) as { githubIssueUrl?: string | null; error?: string };
  if (response.ok) return data.githubIssueUrl ?? null;
  if (response.status === 409) return null;
  if (response.status === 429) throw new FeedbackError("rateLimited", data.error ?? "rate limited");
  if (response.status >= 500) throw new FeedbackError("failed", data.error ?? `HTTP ${response.status}`);
  throw new FeedbackError("validation", data.error ?? `HTTP ${response.status}`);
}

/** The GitHub form of the app's repository (`owner/name`), filled in: the fallback. */
export function feedbackFallbackUrl(repo: string, input: FeedbackInput): string {
  const [prefix, label] = input.category === "bug" ? ["[Bug] ", "bug"] : input.category === "feature" ? ["[Feature Request] ", "enhancement"] : ["[Feedback] ", "feedback"];
  return `https://github.com/${repo}/issues/new?title=${encodeURIComponent(prefix + input.title.trim())}&body=${encodeURIComponent(input.description.trim())}&labels=${encodeURIComponent(label)}`;
}

const CATEGORIES: [FeedbackCategory, string][] = [["general", "Algemeen"], ["bug", "Bug"], ["feature", "Functie"]];

export interface FeedbackDialogProps {
  open: boolean;
  onClose: () => void;
  /** The app's id in the catalogue of the OpenAEC Installer. */
  app: string;
  /** The app's repository as `owner/name`, for the fallback. */
  repo: string;
  appVersion?: string;
}

/** The feedback dialog: kind, title, description, and optionally name and e-mail. */
export function FeedbackDialog({ open, onClose, app, repo, appVersion }: FeedbackDialogProps) {
  const empty: FeedbackInput = { category: "general", title: "", description: "", email: "", fullName: "" };
  const [input, setInput] = useState<FeedbackInput>(empty);
  const [sending, setSending] = useState(false);
  const [sent, setSent] = useState<{ issue: string | null } | null>(null);
  const [error, setError] = useState<FeedbackError | null>(null);
  const set = (part: Partial<FeedbackInput>) => setInput((prev) => ({ ...prev, ...part }));

  useEffect(() => {
    if (open && sent) {
      setInput((prev) => ({ ...empty, email: prev.email, fullName: prev.fullName }));
      setSent(null);
    }
    if (open) setError(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const length = composeFeedback(input.title, input.description).length;
  const canSend = input.title.trim().length > 0 && length >= FEEDBACK_MESSAGE_MIN && length <= FEEDBACK_MESSAGE_MAX && !sending;

  const submit = async () => {
    setSending(true);
    setError(null);
    try {
      setSent({ issue: await sendFeedback(app, input, appVersion) });
    } catch (e) {
      setError(e instanceof FeedbackError ? e : new FeedbackError("failed", String(e)));
    } finally {
      setSending(false);
    }
  };

  const errorText = !error
    ? ""
    : error.kind === "rateLimited"
      ? "Je hebt het afgelopen uur al veel feedback gestuurd. Probeer het later opnieuw."
      : error.kind === "uncertain"
        ? "Geen antwoord ontvangen. Je feedback is mogelijk toch aangekomen; probeer het straks opnieuw."
        : error.kind === "failed"
          ? "Versturen is niet gelukt. Je kunt het GitHub-formulier van deze app gebruiken."
          : `De feedback is niet geaccepteerd: ${error.message}`;

  if (sent) {
    return (
      <Dialog
        open={open}
        title="Feedback verzenden"
        onClose={onClose}
        actions={
          <>
            {sent.issue && <Button onClick={() => window.open(sent.issue!, "_blank", "noopener")}>Issue bekijken</Button>}
            <Button kind="primary" onClick={onClose}>Sluiten</Button>
          </>
        }
      >
        <Banner tone="success" word="Bedankt.">
          {sent.issue ? "Je feedback is verzonden en staat als issue bij deze app." : "Je feedback is verzonden."}
        </Banner>
      </Dialog>
    );
  }

  return (
    <Dialog
      open={open}
      title="Feedback verzenden"
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>Annuleren</Button>
          {error?.kind === "failed" && <Button onClick={() => window.open(feedbackFallbackUrl(repo, input), "_blank", "noopener")}>GitHub-formulier openen</Button>}
          <Button kind="primary" disabled={!canSend} onClick={() => void submit()}>
            {sending ? "Bezig met verzenden…" : "Feedback verzenden"}
          </Button>
        </>
      }
    >
      <div className="oa-feedback-form">
        <div role="radiogroup" aria-label="Soort" className="oa-feedback-kinds">
          {CATEGORIES.map(([id, label]) => (
            <Radio key={id} name="oa-feedback-kind" label={label} checked={input.category === id} onChange={() => set({ category: id })} />
          ))}
        </div>
        <TextField label="Titel" placeholder="Kort waar het over gaat" maxLength={200} value={input.title} onChange={(e) => set({ title: e.target.value })} />
        <TextArea label="Beschrijving" placeholder="Beschrijf je feedback" rows={6} value={input.description} help={`${length}/${FEEDBACK_MESSAGE_MAX}`} onChange={(e) => set({ description: e.target.value.slice(0, FEEDBACK_MESSAGE_MAX) })} />
        <div className="oa-feedback-contact">
          <TextField label="Naam" placeholder="Optioneel" maxLength={200} value={input.fullName} onChange={(e) => set({ fullName: e.target.value })} />
          <TextField label="E-mail" type="email" placeholder="Optioneel, voor een reactie" maxLength={254} value={input.email} onChange={(e) => set({ email: e.target.value })} />
        </div>
        <p className="oa-secondary">Naam en e-mail komen niet in het issue; alleen het team ziet ze.</p>
        {error && <Banner tone={error.kind === "failed" || error.kind === "validation" ? "error" : "warning"}>{errorText}</Banner>}
      </div>
    </Dialog>
  );
}
