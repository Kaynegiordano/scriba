import { createRoot } from "react-dom/client";
import App from "./App";
import Calculator from "./Calculator";
import Conjugation from "./Conjugation";
import Reader from "./Reader";
import "./styles.css";

// Même bundle pour les quatre fenêtres : barre, conjugaison (#conj=verbe), lecture (#lire), calculatrice (#calc)
let hash = "";
try {
  hash = decodeURIComponent(window.location.hash.slice(1));
} catch {
  hash = window.location.hash.slice(1);
}
const root = createRoot(document.getElementById("root")!);

if (hash.startsWith("calc")) {
  document.title = "Scriba — Calculatrice";
  document.documentElement.classList.add("calc-page");
  root.render(<Calculator />);
} else if (hash.startsWith("lire")) {
  document.title = "Scriba — Lecture";
  document.documentElement.classList.add("reader-page");
  root.render(<Reader />);
} else if (hash.startsWith("conj")) {
  document.title = "Scriba — Conjugaison";
  document.documentElement.classList.add("conj-page");
  root.render(<Conjugation initial={hash.split("=")[1] ?? ""} />);
} else {
  document.title = "Scriba";
  root.render(<App />);
}
