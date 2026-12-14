// Synthèse vocale : les voix françaises installées dans Windows (Hortense, Julie, Paul…).

const VOICE_KEY = "scriba.voice";
const hasSpeech = () => typeof window !== "undefined" && "speechSynthesis" in window;

// Référence conservée au niveau du module : empêche le GC Chromium/WebView2 de collecter
// l'utterance en cours et de couper silencieusement onboundary/onend sur les phrases longues.
let activeUtterance: SpeechSynthesisUtterance | null = null;
// Compteur de session pour ignorer les événements asynchrones (canceled/interrupted) d'une lecture précédente.
let generation = 0;

export function frenchVoices(): SpeechSynthesisVoice[] {
  if (!hasSpeech()) return [];
  return speechSynthesis.getVoices().filter((v) => v.lang.toLowerCase().startsWith("fr"));
}

/** Les voix arrivent parfois après le chargement de la page. */
export function onVoices(cb: (voices: SpeechSynthesisVoice[]) => void): () => void {
  const run = () => cb(frenchVoices());
  run();
  if (!hasSpeech()) return () => {};
  speechSynthesis.addEventListener("voiceschanged", run);
  return () => speechSynthesis.removeEventListener("voiceschanged", run);
}

export function savedVoice(): string {
  try {
    return localStorage.getItem(VOICE_KEY) ?? "";
  } catch {
    return "";
  }
}

export function saveVoice(name: string) {
  try {
    localStorage.setItem(VOICE_KEY, name);
  } catch {
    /* préférence non enregistrée, sans gravité */
  }
}

function voiceFor(name: string): SpeechSynthesisVoice | undefined {
  const voices = frenchVoices();
  return voices.find((v) => v.name === name) ?? voices[0];
}

type Options = {
  rate?: number;
  voice?: string;
  /** position (en caractères dans `text`) du mot en train d'être lu */
  onWord?: (charIndex: number) => void;
  onEnd?: () => void;
};

export function speak(text: string, opts: Options = {}) {
  const myGen = ++generation;
  if (activeUtterance) {
    activeUtterance.onend = null;
    activeUtterance.onerror = null;
    activeUtterance.onboundary = null;
    activeUtterance = null;
  }
  if (!hasSpeech()) {
    if (opts.onEnd) queueMicrotask(() => myGen === generation && opts.onEnd!());
    return;
  }
  speechSynthesis.cancel();
  if (!text.trim()) {
    if (opts.onEnd) queueMicrotask(() => myGen === generation && opts.onEnd!());
    return;
  }
  const u = new SpeechSynthesisUtterance(text);
  u.lang = "fr-FR";
  const v = voiceFor(opts.voice ?? savedVoice());
  if (v) u.voice = v;
  u.rate = opts.rate ?? 1;
  if (opts.onWord) {
    u.onboundary = (e) => {
      if (myGen === generation && e.name === "word") opts.onWord!(e.charIndex);
    };
  }
  const finish = () => {
    if (myGen !== generation) return;
    activeUtterance = null;
    opts.onEnd?.();
  };
  u.onend = finish;
  u.onerror = (e) => {
    if (myGen !== generation) return;
    if (e.error === "canceled" || e.error === "interrupted") return;
    finish();
  };
  activeUtterance = u;
  speechSynthesis.speak(u);
}

export function stopSpeaking() {
  generation++;
  if (activeUtterance) {
    activeUtterance.onend = null;
    activeUtterance.onerror = null;
    activeUtterance.onboundary = null;
    activeUtterance = null;
  }
  if (hasSpeech()) speechSynthesis.cancel();
}
