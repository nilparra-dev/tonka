import { reduced } from "./flight";
import { createSound } from "./sound";
import { createStory } from "./story";

function byId(id: string) {
  const element = document.getElementById(id);
  if (!element) throw new Error(`Missing #${id}`);
  return element;
}

const copy = byId("copy");
const command = byId("command");
const feedback = byId("feedback");
let clearFeedback: number | undefined;

copy.hidden = false;
copy.addEventListener("click", async () => {
  if (copy.ariaDisabled === "true") return;
  window.clearTimeout(clearFeedback);
  copy.ariaDisabled = "true";
  try {
    await navigator.clipboard.writeText(command.textContent);
    copy.classList.add("copied");
    feedback.textContent = "Copied";
  } catch {
    copy.classList.remove("copied");
    window.getSelection()?.selectAllChildren(command);
    feedback.textContent = "Select and copy the command";
  } finally {
    copy.ariaDisabled = "false";
  }
  clearFeedback = window.setTimeout(() => {
    feedback.textContent = "";
    copy.classList.remove("copied");
  }, 2000);
});

const root = document.documentElement;
const pause = byId("pause");
const sound = createSound(byId("sound"));
const why = byId("why");
const trace = byId("trace");
const intro = byId("intro");
const advance = createStory(sound);
let previous: number | undefined;
let frame = 0;
let paused = reduced.matches;
let inspection: "closed" | "held" | "pinned" = "closed";

function tick(now: number) {
  advance(now - (previous ?? now));
  previous = now;
  frame = requestAnimationFrame(tick);
}

function updatePlayback() {
  const inspecting = inspection !== "closed";
  const running = !paused && !inspecting && !document.hidden;
  sound.setRunning(running);
  const label = paused ? "Resume animation" : "Pause animation";
  pause.setAttribute("aria-label", label);
  pause.title = label;
  pause.hidden = inspecting;
  root.toggleAttribute("data-paused", !running);
  root.toggleAttribute("data-inspecting", inspecting);
  why.setAttribute("aria-expanded", String(inspecting));
  trace.hidden = !inspecting;
  intro.hidden = inspecting;

  cancelAnimationFrame(frame);
  previous = undefined;
  if (running) frame = requestAnimationFrame(tick);
}

pause.addEventListener("click", () => {
  paused = !paused;
  updatePlayback();
});
reduced.addEventListener("change", () => {
  if (reduced.matches) {
    paused = true;
    updatePlayback();
  }
});
why.hidden = false;
why.addEventListener("click", () => {
  inspection = inspection === "closed" ? "pinned" : "closed";
  updatePlayback();
  if (inspection === "pinned") byId("question").focus({ preventScroll: true });
});
window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !trace.hidden) {
    inspection = "closed";
    why.focus();
    updatePlayback();
    return;
  }
  if (event.code === "Space" && inspection === "held") {
    event.preventDefault();
    return;
  }
  if (event.code !== "Space" || event.repeat || event.altKey || event.metaKey ||
      event.ctrlKey || event.target !== document.body || inspection === "pinned") return;
  event.preventDefault();
  inspection = "held";
  updatePlayback();
});
function release() {
  if (inspection === "held") {
    inspection = "closed";
    updatePlayback();
  }
}
window.addEventListener("keyup", (event) => {
  if (event.code === "Space") release();
});
window.addEventListener("blur", release);
document.addEventListener("visibilitychange", () => {
  if (document.hidden && inspection === "held") inspection = "closed";
  updatePlayback();
});
updatePlayback();
