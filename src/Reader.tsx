import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onVoices, saveVoice, savedVoice, speak, stopSpeaking } from "./speech";
import "./reader.css";

type Piece = { text: string; syll: string[] };

type Prefs = {
  size: number;
  font: string;
  letter: number;
  word: number;
  line: number;
  syllables: boolean;
  ruler: boolean;
  theme: "blanc" | "creme" | "gris" | "sombre";
  rate: number;
};

const DEFAULTS: Prefs = {
  size: 26,
  font: "Verdana",
  letter: 0.04,
  word: 0.18,
  line: 1.9,
  syllables: true,
  ruler: false,
  theme: "creme",
  rate: 0.95,
};

const FONTS = ["OpenDyslexic", "Verdana", "Arial", "Segoe UI", "Comic Sans MS", "Century Gothic", "Tahoma"];
const THEMES: [Prefs["theme"], string, string][] = [
  ["blanc", "Blanc", "#ffffff"],
  ["creme", "Crème", "#fbf6e9"],
  ["gris", "Gris", "#e9ebee"],
  ["sombre", "Sombre", "#0e1015"],
];
const PREFS_KEY = "scriba.reader";
const VALID_THEMES = new Set<Prefs["theme"]>(["blanc", "creme", "gris", "sombre"]);

const clampNum = (v: unknown, min: number, max: number, fallback: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : fallback;

function loadPrefs(): Prefs {
  try {
    const raw = JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") as Partial<Prefs> | null;
    if (!raw || typeof raw !== "object") return DEFAULTS;
    return {
      size: clampNum(raw.size, 16, 48, DEFAULTS.size),
      font: typeof raw.font === "string" && FONTS.includes(raw.font) ? raw.font : DEFAULTS.font,
      letter: clampNum(raw.letter, 0, 0.3, DEFAULTS.letter),
      word: clampNum(raw.word, 0, 0.8, DEFAULTS.word),
      line: clampNum(raw.line, 1.3, 2.8, DEFAULTS.line),
      syllables: typeof raw.syllables === "boolean" ? raw.syllables : DEFAULTS.syllables,
      ruler: typeof raw.ruler === "boolean" ? raw.ruler : DEFAULTS.ruler,
      theme: typeof raw.theme === "string" && VALID_THEMES.has(raw.theme as Prefs["theme"]) ? (raw.theme as Prefs["theme"]) : DEFAULTS.theme,
      rate: clampNum(raw.rate, 0.6, 1.4, DEFAULTS.rate),
    };
  } catch {
    return DEFAULTS;
  }
}

/** Morceaux de lecture : une phrase (ou un paragraphe) à la fois, sans blocs purement vides. */
function chunks(pieces: Piece[]): { from: number; to: number }[] {
  const out: { from: number; to: number }[] = [];
  let from = 0;
  const push = (a: number, b: number) => {
    if (a < b && pieces.slice(a, b).some((p) => p.text.trim().length > 0)) {
      out.push({ from: a, to: b });
    }
  };
  pieces.forEach((p, i) => {
    if (!p.syll.length && /[.!?;:\n]/.test(p.text)) {
      push(from, i + 1);
      from = i + 1;
    }
  });
  push(from, pieces.length);
  return out;
}

export default function Reader() {
  const [text, setText] = useState("");
  const [pieces, setPieces] = useState<Piece[]>([]);
  const [prefs, setPrefs] = useState<Prefs>(loadPrefs);
  const [panel, setPanel] = useState(false);
  const [editing, setEditing] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [current, setCurrent] = useState(-1);
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  const [voice, setVoice] = useState(savedVoice());
  const [rulerY, setRulerY] = useState<number | null>(null);
  const [maximized, setMaximized] = useState(false);
  const page = useRef<HTMLDivElement>(null);
  const stopRef = useRef(false);
  const syllSeq = useRef(0);
  const rateRef = useRef(prefs.rate);
  const voiceRef = useRef(voice);
  rateRef.current = prefs.rate;
  voiceRef.current = voice;
  const win = useMemo(() => getCurrentWindow(), []);
  const latest = useRef({ playing, editing, play: (_?: number) => {}, stop: () => {} });

  // texte reçu de Scriba (sélection ou phrase en cours)
  useEffect(() => {
    invoke<string>("reading_text").then(setText).catch(() => {});
    win.isMaximized().then(setMaximized).catch(() => {});
    const offResize = win.onResized(() => {
      win.isMaximized().then(setMaximized).catch(() => {});
    });
    const off = listen<string>("reader-text", (e) => {
      latest.current.stop();
      setEditing(false);
      setText(e.payload);
    });
    const offVoices = onVoices(setVoices);
    const keys = (e: KeyboardEvent) => {
      const l = latest.current;
      if (e.key === "Escape") win.close().catch(() => {});
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (e.key === " " && !l.editing && tag !== "TEXTAREA" && tag !== "INPUT" && tag !== "SELECT" && tag !== "BUTTON") {
        e.preventDefault();
        l.playing ? l.stop() : l.play();
      }
    };
    window.addEventListener("keydown", keys);
    return () => {
      off.then((f) => f()).catch(() => {});
      offResize.then((f) => f()).catch(() => {});
      offVoices();
      window.removeEventListener("keydown", keys);
      stopSpeaking();
    };
  }, [win]);

  useEffect(() => {
    const seq = ++syllSeq.current;
    const delay = editing ? 180 : 0;
    const timer = setTimeout(() => {
      invoke<Piece[]>("syllabify", { text })
        .then((res) => {
          if (seq === syllSeq.current) setPieces(res);
        })
        .catch(() => {});
    }, delay);
    return () => clearTimeout(timer);
  }, [text, editing]);

  useEffect(() => {
    if (current < 0 || !page.current) return;
    const el = page.current.querySelector<HTMLElement>(".word.speaking");
    el?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [current]);

  useEffect(() => {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
    } catch {
      /* préférences non enregistrées, sans gravité */
    }
  }, [prefs]);

  // début (en caractères) de chaque morceau dans le texte
  const offsets = useMemo(() => {
    const o: number[] = [];
    let n = 0;
    for (const p of pieces) {
      o.push(n);
      n += p.text.length;
    }
    return o;
  }, [pieces]);

  const set = <K extends keyof Prefs>(k: K, v: Prefs[K]) => setPrefs((p) => ({ ...p, [k]: v }));

  function play(startAt = 0) {
    const parts = chunks(pieces).filter((c) => c.to > startAt);
    if (!parts.length) return;
    stopRef.current = false;
    setPlaying(true);
    const next = (k: number) => {
      if (stopRef.current || k >= parts.length) {
        setPlaying(false);
        setCurrent(-1);
        return;
      }
      const from = Math.max(parts[k].from, startAt);
      const slice = pieces.slice(from, parts[k].to);
      const chunkText = slice.map((p) => p.text).join("");
      if (!chunkText.trim()) {
        next(k + 1);
        return;
      }
      const base = offsets[from] ?? 0;
      speak(chunkText, {
        rate: rateRef.current,
        voice: voiceRef.current,
        onWord: (ci) => {
          const pos = base + ci;
          let idx = from;
          while (idx + 1 < pieces.length && offsets[idx + 1] <= pos) idx++;
          setCurrent(idx);
        },
        onEnd: () => next(k + 1),
      });
    };
    next(0);
  }

  function stop() {
    stopRef.current = true;
    stopSpeaking();
    setPlaying(false);
    setCurrent(-1);
  }

  latest.current = { playing, editing, play, stop };

  async function paste() {
    stop();
    setEditing(false);
    try {
      setText(await invoke<string>("clipboard_text"));
    } catch {
      /* presse-papiers inaccessible */
    }
  }

  const style = {
    fontSize: `${prefs.size}px`,
    fontFamily: `"${prefs.font}", Verdana, sans-serif`,
    letterSpacing: `${prefs.letter}em`,
    wordSpacing: `${prefs.word}em`,
    lineHeight: prefs.line,
  } as React.CSSProperties;

  return (
    <div className={`reader theme-${prefs.theme}`}>
      <header className="titlebar" data-tauri-drag-region>
        <span className="title" data-tauri-drag-region>
          Lecture
        </span>
        <div className="tools">
          {playing ? (
            <button className="primary" onClick={stop} title="Arrêter (Espace)">
              <svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2" /></svg>
              Arrêter
            </button>
          ) : (
            <button className="primary" onClick={() => play()} disabled={!pieces.length} title="Lire à voix haute (Espace)">
              <svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor"><path d="M6 4l14 8-14 8z" /></svg>
              Lire
            </button>
          )}
          <label className="rate" title="Vitesse de lecture">
            <span>Vitesse</span>
            <input type="range" min={0.6} max={1.4} step={0.05} value={prefs.rate} onChange={(e) => set("rate", +e.target.value)} />
            <span className="val-badge">{prefs.rate.toFixed(2)}×</span>
          </label>
          <button onClick={() => setPanel((p) => !p)} className={panel ? "on" : ""} aria-expanded={panel} aria-label="Options d'affichage" title="Taille, police, espacement…">
            Aa
          </button>
          <button onClick={() => { stop(); setEditing((x) => !x); }} className={editing ? "on" : ""} aria-pressed={editing} title="Modifier le texte">
            Modifier
          </button>
          <button onClick={paste} title="Lire le texte copié">
            Coller
          </button>
        </div>
        <div className="win-buttons">
          <button onClick={() => win.minimize().catch(() => {})} aria-label="Réduire" title="Réduire">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="M5 12h14" /></svg>
          </button>
          <button onClick={() => win.toggleMaximize().catch(() => {})} aria-label={maximized ? "Restaurer" : "Agrandir"} title={maximized ? "Restaurer" : "Agrandir"}>
            {maximized ? (
              <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><rect x="4" y="7" width="13" height="13" rx="2" /><path d="M8 7V5a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-2" /></svg>
            ) : (
              <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><rect x="4" y="4" width="16" height="16" rx="2" /></svg>
            )}
          </button>
          <button className="close" onClick={() => win.close().catch(() => {})} aria-label="Fermer" title="Fermer (Échap)">
            <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>
          </button>
        </div>
      </header>

      {panel && (
        <section className="panel">
          <label>
            Taille
            <input type="range" min={16} max={48} value={prefs.size} onChange={(e) => set("size", +e.target.value)} />
            <span className="val-badge">{prefs.size} px</span>
          </label>
          <label>
            Police
            <select value={prefs.font} onChange={(e) => set("font", e.target.value)}>
              {FONTS.map((f) => (
                <option key={f} value={f} style={{ fontFamily: f }}>
                  {f}
                </option>
              ))}
            </select>
          </label>
          <label>
            Lettres
            <input type="range" min={0} max={0.3} step={0.01} value={prefs.letter} onChange={(e) => set("letter", +e.target.value)} />
          </label>
          <label>
            Mots
            <input type="range" min={0} max={0.8} step={0.02} value={prefs.word} onChange={(e) => set("word", +e.target.value)} />
          </label>
          <label>
            Lignes
            <input type="range" min={1.3} max={2.8} step={0.05} value={prefs.line} onChange={(e) => set("line", +e.target.value)} />
          </label>
          <label className="check">
            <input type="checkbox" checked={prefs.syllables} onChange={(e) => set("syllables", e.target.checked)} />
            Syllabes en couleur
          </label>
          <label className="check">
            <input type="checkbox" checked={prefs.ruler} onChange={(e) => set("ruler", e.target.checked)} />
            Règle de lecture
          </label>
          <div className="theme-swatches" role="group" aria-label="Fond de lecture">
            <span>Fond</span>
            {THEMES.map(([v, n, bg]) => (
              <button
                key={v}
                type="button"
                className={"swatch-btn" + (prefs.theme === v ? " on" : "")}
                style={{ background: bg }}
                onClick={() => set("theme", v)}
                title={n}
                aria-label={n}
              />
            ))}
          </div>
          {voices.length > 0 && (
            <label>
              Voix
              <select
                value={voice || voices[0]?.name}
                onChange={(e) => {
                  setVoice(e.target.value);
                  saveVoice(e.target.value);
                }}
              >
                {voices.map((v) => (
                  <option key={v.name} value={v.name}>
                    {v.name.replace(/^Microsoft /, "").replace(/ - .*$/, "")}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button type="button" onClick={() => setPrefs(DEFAULTS)} title="Rétablir les réglages par défaut">
            Réinitialiser
          </button>
        </section>
      )}

      {editing ? (
        <textarea
          className="editor"
          style={style}
          value={text}
          autoFocus
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
          placeholder="Écris ou colle un texte ici…"
        />
      ) : (
        <div
          className="page"
          ref={page}
          style={style}
          onMouseMove={(e) => {
            if (!prefs.ruler || !page.current) return;
            const r = page.current.getBoundingClientRect();
            setRulerY(e.clientY - r.top + page.current.scrollTop);
          }}
          onMouseLeave={() => setRulerY(null)}
        >
          {prefs.ruler && rulerY !== null && (
            <div className="ruler" style={{ top: rulerY - (prefs.size * prefs.line) / 2, height: prefs.size * prefs.line }} />
          )}
          <div className="page-inner">
            {!pieces.length && (
              <p className="empty">
                Sélectionne un texte dans n'importe quelle application, puis appuie sur <b>Ctrl+Alt+R</b>.
                <br />
                Tu peux aussi le copier et cliquer sur <b>Coller</b>, ou l'écrire avec <b>Modifier</b>.
              </p>
            )}
            {pieces.map((p, i) =>
              p.syll.length ? (
                <span
                  key={i}
                  role="button"
                  tabIndex={0}
                  className={"word" + (i === current ? " speaking" : "")}
                  onClick={() => (playing ? (stop(), play(i)) : speak(p.text, { rate: prefs.rate, voice }))}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      e.stopPropagation();
                      playing ? (stop(), play(i)) : speak(p.text, { rate: prefs.rate, voice });
                    }
                  }}
                  title="Clique pour écouter ce mot"
                >
                  {prefs.syllables && p.syll.length > 1
                    ? p.syll.map((s, k) => (
                        <span key={k} className={`sy${k % 2}`}>
                          {s}
                        </span>
                      ))
                    : p.text}
                </span>
              ) : (
                <span key={i}>{p.text}</span>
              ),
            )}
          </div>
        </div>
      )}
    </div>
  );
}
