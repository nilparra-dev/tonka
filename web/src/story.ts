import { arrival, compact, departure, find, flightDuration, launch, rest } from "./flight";
import { sit, walk, type Walk } from "./walk";
import type { createSound } from "./sound";

const targets = { adopt: "core", linked: "cli", first: "core", second: "cli", done: "git", why: "output" };
type Scene = Walk
  | { kind: "shot"; step: keyof typeof targets }
  | { kind: "type" }
  | { kind: "exit" };

const chapters: { story: HTMLElement; scenes: Scene[] }[] = [
  { story: find("#adopt"), scenes: [
    { kind: "shot", step: "adopt" },
    { kind: "shot", step: "linked" },
    { kind: "type" },
    { kind: "shot", step: "first" },
    { kind: "shot", step: "second" },
    { kind: "shot", step: "done" },
    { kind: "shot", step: "why" },
    { kind: "exit" },
  ] },
  { story: find("#near"), scenes: [
    { kind: "stand", tired: true, duration: 8400 },
    { kind: "walk", from: "home", to: "core", step: "first", duration: 4800 },
    { kind: "walk", from: "core", to: "cli", step: "second", duration: 5700 },
    { kind: "home", from: "cli", duration: 3900 },
    { kind: "shot", step: "done" },
    { kind: "shot", step: "why" },
    { kind: "exit" },
  ] },
  { story: find("#review"), scenes: [
    { kind: "stand", tired: false, duration: 2200 },
    { kind: "walk", from: "home", to: "core", step: "first", duration: 4300 },
    { kind: "walk", from: "core", to: "cli", step: "second", duration: 5400 },
    { kind: "walk", from: "cli", to: "git", step: "done", duration: 5200 },
    { kind: "home", from: "git", duration: 4100 },
    { kind: "shot", step: "why" },
    { kind: "exit" },
  ] },
];

const root = document.documentElement;

// The SVG uncovers eight letters in steps between 44% and 58% of its 3.8s loop.
function lettersShown(time: number) {
  const progress = (time / 3800 - .44) / .14;
  return Math.floor(Math.max(0, Math.min(1, progress)) * 8);
}

export function createStory(sound: ReturnType<typeof createSound>) {
  let chapter = 0;
  let index = 0;
  let elapsed = 0;
  let flight: ReturnType<typeof launch> | undefined;
  let walker: ReturnType<typeof walk> | undefined;
  let lastStep = 0;

  function resize() {
    flight = undefined;
    walker = undefined;
  }
  window.addEventListener("resize", resize);
  document.fonts.ready.then(resize);

  function enter(story: HTMLElement, scene: Scene) {
    if (index === 0) {
      chapters.forEach(item => { item.story.hidden = item.story !== story; });
      story.querySelectorAll(".resolved").forEach(node => node.classList.remove("resolved"));
      root.dataset.layout = story.id === "adopt" ? "open" : story.id;
      root.dataset.step = story.id === "adopt" ? "plain" : "linked";
      root.dataset.target = "core";
    }
    if (scene.kind === "type") {
      root.toggleAttribute("data-typing", true);
      root.dataset.layout = "split";
    }
    if (scene.kind === "walk") {
      if (scene.to === "git") root.dataset.layout = "stamp";
      root.dataset.target = scene.to;
    }
    root.toggleAttribute("data-exiting", scene.kind === "exit");
  }

  function hit(step: keyof typeof targets, story: HTMLElement, pan: number) {
    root.dataset.step = step;
    const target = find(`#${story.id} .${root.dataset.target}`);
    if (step === "first" || step === "second") target.classList.add("resolved");
    target.classList.add("hit");
    if (target.clientWidth) sound.play(step === "done" ? "close" : "land", pan);
  }

  return function advance(delta: number) {
    const current = chapters[chapter];
    const scene = current.scenes[index];
    const story = current.story;
    if (elapsed === 0) enter(story, scene);
    const before = elapsed;
    elapsed += delta;
    const crossed = (ms: number) => before < ms && elapsed >= ms;
    const duration = scene.kind === "shot" ? flightDuration
      : scene.kind === "type" ? 3900 : scene.kind === "exit" ? 500 : scene.duration;

    if (scene.kind === "type") {
      if (lettersShown(elapsed) > lettersShown(before)) sound.play("key");
    } else if (scene.kind === "shot") {
      if (!flight) {
        const target = compact.matches && scene.step === "why" ? "core" : targets[scene.step];
        root.dataset.target = target;
        flight = launch(find(`#${story.id} .${target}`));
      }
      if (flight.visible && crossed(departure) && elapsed < arrival) sound.play("launch", flight.pan * .4);
      if (crossed(arrival)) hit(scene.step, story, flight.pan);
      flight.draw(elapsed);
    } else if (scene.kind !== "exit") {
      walker ??= walk(scene, story);
      const step = walker.draw(elapsed);
      if (scene.kind === "stand") {
        if (scene.tired && crossed(departure)) sound.play("fizzle");
        if (crossed(duration - 1050)) sound.play("pop");
      }
      if (step !== undefined && step > lastStep) {
        sound.play("step", walker.pan);
        lastStep = step;
      }
      if (scene.kind === "walk" && crossed(walker.arrival)) hit(scene.step, story, walker.pan);
    }

    if (elapsed < duration) return;
    if (scene.kind === "home") sit();
    if (scene.kind === "shot") rest();
    root.removeAttribute("data-typing");
    story.querySelector(".hit")?.classList.remove("hit");
    flight = undefined;
    walker = undefined;
    lastStep = 0;
    elapsed = 0;
    index = (index + 1) % current.scenes.length;
    if (index === 0) chapter = (chapter + 1) % chapters.length;
  };
}
