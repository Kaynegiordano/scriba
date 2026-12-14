import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "./conjugation.css";

type Row = { person: number; pronoun: string; aux: string; form: string };
type Tense = { mode: string; name: string; tip: string; rows: Row[] };
type Table = {
  verb: string;
  pronominal: boolean;
  aspirate: boolean;
  group: string;
  aux: string;
  present_participle: string;
  past_participle: string;
  tenses: Tense[];
};
type Choice = { verb: string; hint: string };

// Terminaisons à colorier, par temps et par personne (la plus longue qui correspond)
const ENDINGS: Record<string, string[][]> = {
  "Indicatif|Présent": [["e", "s", "x"], ["es", "s", "x"], ["e", "t", "d", "a"], ["ons"], ["ez", "es"], ["ent", "ont"]],
  "Indicatif|Imparfait": [["ais"], ["ais"], ["ait"], ["ions"], ["iez"], ["aient"]],
  "Indicatif|Futur simple": [["ai"], ["as"], ["a"], ["ons"], ["ez"], ["ont"]],
  "Indicatif|Passé simple": [
    ["ai", "is", "us", "ins"],
    ["as", "is", "us", "ins"],
    ["a", "it", "ut", "int"],
    ["âmes", "îmes", "ûmes", "înmes"],
    ["âtes", "îtes", "ûtes", "întes"],
    ["èrent", "irent", "urent", "inrent"],
  ],
  "Conditionnel|Présent": [["ais"], ["ais"], ["ait"], ["ions"], ["iez"], ["aient"]],
  "Subjonctif|Présent": [["e", "s"], ["es", "s"], ["e", "t"], ["ions", "yons"], ["iez", "yez"], ["ent"]],
  "Subjonctif|Imparfait": [
    ["asse", "isse", "usse", "insse"],
    ["asses", "isses", "usses", "insses"],
    ["ât", "ît", "ût", "înt"],
    ["assions", "issions", "ussions", "inssions"],
    ["assiez", "issiez", "ussiez", "inssiez"],
    ["assent", "issent", "ussent", "inssent"],
  ],
  "Impératif|Présent": [["e", "s", "a"], ["ons"], ["ez", "es"]],
};

function split(form: string, tense: Tense, person: number): [string, string, string] {
  const list = ENDINGS[`${tense.mode}|${tense.name}`]?.[person] ?? [];
  let core = form;
  let suffix = "";
  if (tense.mode === "Impératif" && tense.name === "Présent") {
    const m = form.match(/^(.*)(-(?:toi|nous|vous))$/);
    if (m) {
      core = m[1];
      suffix = m[2];
    }
  }
  const end = list.filter((e) => core.endsWith(e) && core.length > e.length).sort((a, b) => b.length - a.length)[0];
  return end ? [core.slice(0, -end.length), end, suffix] : [core, "", suffix];
}

function formatInfinitive(verb: string, pronominal: boolean, aspirate: boolean): string {
  if (!pronominal) return verb;
  const elide = /^[aeiouyàâäéèêëîïôöùûüœæh]/i.test(verb) && !(verb.toLowerCase().startsWith("h") && aspirate);
  return (elide ? "s'" : "se ") + verb;
}

const MODES = ["Indicatif", "Conditionnel", "Subjonctif", "Impératif"];
const COMMON_VERBS = ["être", "avoir", "aller", "faire", "pouvoir", "vouloir", "prendre", "finir", "savoir", "voir"];

export default function Conjugation({ initial }: { initial: string }) {
  const [query, setQuery] = useState(initial);
  const [choices, setChoices] = useState<Choice[]>([]);
  const [active, setActive] = useState(0);
  const [open, setOpen] = useState(false);
  const [table, setTable] = useState<Table | null>(null);
  const [notFound, setNotFound] = useState("");
  const [maximized, setMaximized] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const searchSeq = useRef(0);
  const blurTimer = useRef<number | null>(null);
  const openRef = useRef(open);
  openRef.current = open;
  const win = useMemo(() => getCurrentWindow(), []);

  const load = async (verb: string) => {
    const clean = verb.trim();
    if (!clean) return;
    try {
      const t = await invoke<Table | null>("conj_table", { verb: clean });
      if (t) {
        setTable(t);
        setQuery(formatInfinitive(t.verb, t.pronominal, t.aspirate));
        setNotFound("");
        setOpen(false);
      } else {
        setNotFound(clean);
      }
    } catch {
      /* erreur IPC ignorée */
    }
  };

  useEffect(() => {
    if (initial) load(initial);
    input.current?.focus();
    input.current?.select();
    win.isMaximized().then(setMaximized).catch(() => {});
    const offResize = win.onResized(() => {
      win.isMaximized().then(setMaximized).catch(() => {});
    });
    const off = listen<string>("conj-open", (e) => {
      load(e.payload);
      input.current?.focus();
    });
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (openRef.current) {
        setOpen(false);
        return;
      }
      win.close().catch(() => {});
    };
    window.addEventListener("keydown", esc);
    return () => {
      if (blurTimer.current !== null) clearTimeout(blurTimer.current);
      off.then((f) => f()).catch(() => {});
      offResize.then((f) => f()).catch(() => {});
      window.removeEventListener("keydown", esc);
    };
  }, [win]);

  // propositions pendant la frappe (avec garde d'annulation)
  useEffect(() => {
    if (!open) return;
    const seq = ++searchSeq.current;
    const id = setTimeout(async () => {
      try {
        const res = await invoke<Choice[]>("conj_search", { query });
        if (seq !== searchSeq.current) return;
        setChoices(res);
        setActive(0);
      } catch {
        /* erreur IPC ignorée */
      }
    }, 60);
    return () => clearTimeout(id);
  }, [query, open]);

  const queryIsPronominal = /^\s*(se\s+|s['’])/i.test(query);

  const onKey = async (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      setActive((a) => Math.min(a + 1, Math.max(0, choices.length - 1)));
      e.preventDefault();
    } else if (e.key === "ArrowUp") {
      setActive((a) => Math.max(a - 1, 0));
      e.preventDefault();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (open && choices[active]) {
        const target = choices[active].verb;
        load(queryIsPronominal ? `se ${target}` : target);
      } else if (query.trim()) {
        // recherche immédiate si Entrée pressé avant la fin du debounce
        try {
          const direct = await invoke<Table | null>("conj_table", { verb: query.trim() });
          if (direct) {
            setTable(direct);
            setQuery(formatInfinitive(direct.verb, direct.pronominal, direct.aspirate));
            setNotFound("");
            setOpen(false);
            return;
          }
          const res = await invoke<Choice[]>("conj_search", { query });
          if (res[0]) {
            load(queryIsPronominal ? `se ${res[0].verb}` : res[0].verb);
          } else {
            setNotFound(query.trim());
          }
        } catch {
          /* erreur IPC ignorée */
        }
      }
    }
  };

  return (
    <div className="conj">
      <header className="titlebar" data-tauri-drag-region>
        <span className="title" data-tauri-drag-region>
          Conjugaison
        </span>
        <div className="search">
          <input
            ref={input}
            role="combobox"
            aria-label="Rechercher un verbe"
            aria-expanded={open && choices.length > 0}
            aria-controls="conj-choices"
            aria-activedescendant={open && choices[active] ? `conj-opt-${active}` : undefined}
            value={query}
            placeholder="Un verbe : manger, finir, ou même « mangeaient »…"
            onChange={(e) => {
              setQuery(e.target.value);
              setNotFound("");
              setOpen(true);
            }}
            onFocus={() => query && setOpen(true)}
            onBlur={() => {
              if (blurTimer.current !== null) clearTimeout(blurTimer.current);
              blurTimer.current = window.setTimeout(() => setOpen(false), 120);
            }}
            onKeyDown={onKey}
            spellCheck={false}
          />
          {open && choices.length > 0 && (
            <ul id="conj-choices" role="listbox" className="choices">
              {choices.map((c, i) => (
                <li
                  key={c.verb}
                  id={`conj-opt-${i}`}
                  role="option"
                  aria-selected={i === active}
                  className={i === active ? "active" : ""}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    load(queryIsPronominal ? `se ${c.verb}` : c.verb);
                  }}
                >
                  <span>{c.verb}</span>
                  {c.hint && <small>{c.hint}</small>}
                </li>
              ))}
            </ul>
          )}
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

      {notFound && (
        <div className="not-found" role="status">
          Aucun verbe trouvé pour « {notFound} ».
        </div>
      )}

      {!table && (
        <div className="empty">
          <p>Tape un verbe à l'infinitif, ou une forme que tu as écrite.</p>
          <p className="muted">Astuce : dans n'importe quelle application, Ctrl+Alt+C ouvre ce tableau sur le dernier verbe que tu as écrit.</p>
          <div className="quick-verbs">
            {COMMON_VERBS.map((v) => (
              <button key={v} className="quick-verb" onClick={() => load(v)}>
                {v}
              </button>
            ))}
          </div>
        </div>
      )}

      {table && (
        <main>
          <section className="verb-head">
            <h1>{formatInfinitive(table.verb, table.pronominal, table.aspirate)}</h1>
            <div className="facts">
              <span className="pill">{table.group}</span>
              <button
                className={"pill toggle" + (table.pronominal ? " on" : "")}
                aria-pressed={table.pronominal}
                onClick={() => load((table.pronominal ? "" : "se ") + table.verb)}
                title="Voir le verbe à la forme pronominale (se laver) ou non"
              >
                forme pronominale
              </button>
              <span className="pill">
                auxiliaire <b>{table.aux}</b>
              </span>
              {table.past_participle && (
                <span className="pill">
                  participe passé <b>{table.past_participle}</b>
                </span>
              )}
              {table.present_participle && (
                <span className="pill">
                  participe présent <b>{table.present_participle}</b>
                </span>
              )}
            </div>
            <div className="mode-jumps">
              {MODES.filter((mode) => table.tenses.some((t) => t.mode === mode)).map((mode) => (
                <button
                  key={mode}
                  className="mode-jump"
                  onClick={() => document.getElementById(`mode-${mode}`)?.scrollIntoView({ behavior: "smooth", block: "start" })}
                >
                  {mode}
                </button>
              ))}
            </div>
          </section>

          {MODES.map((mode) => {
            const tenses = table.tenses.filter((t) => t.mode === mode);
            if (!tenses.length) return null;
            return (
              <section key={mode} id={`mode-${mode}`} className="mode">
                <h2>{mode}</h2>
                <div className="grid">
                  {tenses.map((t) => (
                    <article key={t.name} className={"tense" + (t.rows[0]?.aux ? " compound" : "")}>
                      <h3>{t.name}</h3>
                      {t.tip && <p className="tip">{t.tip}</p>}
                      <ul>
                        {t.rows.map((r, i) => {
                          const [stem, end, suffix] = split(r.form, t, r.person);
                          const full = `${r.pronoun}${r.aux}${r.form}`;
                          return (
                            <li key={i} title={full}>
                              <span className="pron">{r.pronoun}</span>
                              {r.aux && <span className="aux">{r.aux}</span>}
                              <span className="form">
                                {stem}
                                <em>{end}</em>
                                {suffix}
                              </span>
                            </li>
                          );
                        })}
                      </ul>
                    </article>
                  ))}
                </div>
              </section>
            );
          })}
          <p className="credit">Conjugaisons : Verbiste (Pierre Sarrazin, licence GPL)</p>
        </main>
      )}
    </div>
  );
}
