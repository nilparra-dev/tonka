import { compact, ease, find, launch, lookAt, part, reduced, rest, type Point } from "./flight";
import { gesture, recoverArms, step, travel } from "./limbs";

type Stop = "core" | "cli" | "git";
export type Walk =
  | { kind: "stand"; tired: boolean; duration: number }
  | { kind: "walk"; from: Stop | "home"; to: Stop; step: "first" | "second" | "done"; duration: number }
  | { kind: "home"; from: Stop; duration: number };

const actor = find<HTMLElement>(".actor");
const stage = find<HTMLElement>(".glance");
const eyes = find<SVGGElement>(".glance .eyes");
const smile = find<SVGPathElement>(".glance .smile");

const ramp = (time: number, start: number, duration: number) => ease(part((time - start) / duration));
const wave = (time: number, start: number, duration: number) => Math.sin(Math.PI * part((time - start) / duration)) ** 2;

function pose(offset: Point, scale: number, tilt: number) {
  actor.style.transform = `translate(${offset.x}px, ${offset.y}px) rotate(${tilt}deg) scale(${scale})`;
}

export function sit() {
  document.documentElement.removeAttribute("data-walking");
  actor.style.removeProperty("transform");
  actor.style.removeProperty("--heat");
  smile.style.removeProperty("opacity");
  rest();
}

function stand(time: number, duration: number, tired: boolean, scale: number, bounce: number) {
  const grow = ramp(time, duration - 1380, 680);
  const spring = wave(time, duration - 1340, 830);
  const droop = tired ? ramp(time, 900, 930) * (1 - ramp(time, 5430, 1210)) : 0;
  const breath = tired ? wave(time, 1760, 1010) + .82 * wave(time, 2880, 1310) : 0;
  const wipe = tired ? ramp(time, 4140, 640) * (1 - ramp(time, 5420, 750)) : 0;
  const sweep = ramp(time, 4770, 540);
  const blink = Math.max(wave(time, duration - 1800, 270), wipe * .87);
  const heat = tired ? ramp(time, 750, 1910) * (1 - ramp(time, 4580, 2360)) : 0;
  actor.style.setProperty("--heat", `${heat * (94 - breath * 17)}%`);
  const dip = wave(time, duration - 1720, 470);
  const y = droop * 15 + (dip * 6 - breath * 9 - spring * 19) * bounce;
  pose({ x: 0, y }, .82 - (.82 - scale) * grow + breath * .028, (-10 * droop + breath * 4 + wipe * 13) * bounce);
  eyes.style.transform = `scaleY(${(1 - .63 * droop + .19 * breath) * (1 - .9 * blink)})`;
  if (!tired || time > 1450) lookAt(wipe, 1, 1 - grow, false);
  recoverArms(tired ? ramp(time, 3250, 620) : grow, wipe, sweep, tired ? part((time - 2370) / 1600) : 0);
  step(grow + spring * .14);
}

export function walk(scene: Walk, story: HTMLElement) {
  sit();
  document.documentElement.toggleAttribute("data-walking", true);
  const box = stage.getBoundingClientRect();
  const center = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  const small = compact.matches;
  const gentle = reduced.matches;
  const scale = small ? .65 : .55;
  const unit = actor.clientWidth * scale / 160;
  const home = { x: 0, y: 0, facing: 1 };
  function stop(name: Stop | "home") {
    if (name === "home") return home;
    const node = find<HTMLElement>(`#${story.id} .${name}`);
    const line = (node.querySelector(".line") ?? node).getBoundingClientRect();
    if (!line.width) return home;
    if (small) {
      // On phones, walk under the line and reach up to touch it.
      const onLeft = name === "git" || (name === "core") === (story.id === "near");
      const comment = node.querySelector(".comment")?.getBoundingClientRect() ?? line;
      const contact = onLeft ? comment.left + 16 * unit : comment.right - 18 * unit;
      const x = Math.max(34 * unit, Math.min(innerWidth - 34 * unit, contact));
      return { x: x - center.x, y: line.bottom + 30 * unit - center.y, facing: onLeft ? -1 : 1 };
    }
    const facing = line.left < center.x ? -1 : 1;
    const contact = facing < 0 ? line.right : line.left;
    return { x: contact - facing * 36 * unit - center.x, y: line.top + line.height / 2 - center.y, facing };
  }
  const from = scene.kind === "stand" ? home : stop(scene.from);
  const to = scene.kind === "walk" ? stop(scene.to) : home;
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const direction = Math.sign(dx) || to.facing;
  const pan = Math.tanh(to.x / 400) * .55;
  let miss = scene.kind === "stand" && scene.tired ? launch(find(`#${story.id} .core`), "fizzle") : undefined;
  const arrival = scene.duration - 1550;
  const start = scene.kind === "home" ? 220 : 390;
  const moving = arrival - start - (scene.kind === "home" ? 150 : 540);
  const steps = Math.max(4, Math.min(Math.round(moving / 180), Math.round(Math.hypot(dx, dy) / (unit * 14))));
  const bounce = gentle ? .5 : 1;

  function draw(time: number) {
    if (scene.kind === "stand") {
      if (miss && time > 1450) {
        rest();
        miss = undefined;
      }
      miss?.draw(time);
      stand(time, scene.duration, scene.tired, scale, bounce);
      return 0;
    }

    const progress = part((time - start) / moving);
    const distance = travel(progress);
    const stride = ease(part(Math.min(progress, 1 - progress) / .16));
    const phase = (progress * steps - .5) * Math.PI;
    const hold = scene.kind === "walk" ? ramp(time, 50, 490) * (1 - ramp(time, arrival + 310, 540)) : 0;
    const press = scene.kind === "walk" ? ramp(time, arrival - 530, 530) * (1 - ramp(time, arrival + 195, 510)) : 0;
    const release = scene.kind === "walk" ? ramp(time, arrival, 285) : 0;
    const jump = scene.kind === "home" ? wave(time, arrival, 690)
      : scene.to === "git" ? wave(progress, .36, .34) : 0;
    const fold = scene.kind === "home" ? ramp(time, arrival + 310, 700) : 0;
    const grin = ramp(time, arrival + 80, 175) * (1 - ramp(time, arrival + 740, 290));
    const facing = scene.kind === "walk" ? to.facing : direction;
    const grounded = stride * (1 - jump);
    const settle = wave(time, start + moving - 155, 330);
    const lift = ((Math.cos(phase) ** 2 * 1.55 - .5) * grounded - 1.1 * settle) * bounce + (small ? press * 2 : 0);
    const sway = (.75 * Math.cos(phase) * grounded + facing * press) * bounce;
    const lean = (grounded * (direction * 2 + Math.sin(phase - .3) * 2.4) + press * facing * 2) * bounce;
    const x = from.x + dx * distance + unit * sway;
    const y = from.y + dy * distance - unit * (lift + jump * (small ? 7 : 14) * bounce);
    pose({ x, y }, scale + (.82 - scale) * fold, lean);
    step(1 - fold, { progress, steps, dx: dx / unit, dy: dy / unit, lift, sway, tilt: lean, jump, stride });
    gesture({ phase, stride, facing, small, hold, press, release, jump, fold });
    const turn = ramp(time, 0, 325);
    const aim = ramp(time, arrival - 770, 440);
    const glance = from.facing * (1 - turn) + direction * turn;
    const vertical = small ? -3 * (1 - turn + aim) : 0;
    lookAt(glance + (to.facing - glance) * aim, vertical, (scene.from === "home" ? turn : 1) * (1 - fold), false);
    const blink = wave(time, 180, 160);
    eyes.style.transform = `scaleY(${part(1 - grin * 2) * (1 - .9 * blink)})`;
    smile.style.opacity = String(part(grin * 2 - 1));
    // Let the next footfall sound when Glance lands after skipping to Git.
    return jump > .1 ? undefined : Math.floor(progress * steps);
  }
  return { draw, arrival, pan };
}
