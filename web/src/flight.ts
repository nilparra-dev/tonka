export type Point = { x: number; y: number };

export function find<T extends Element>(selector: string) {
  const element = document.querySelector<T>(selector);
  if (!element) throw new Error(`Missing ${selector}`);
  return element;
}

const layer = find<SVGSVGElement>(".flight");
const head = find<SVGGElement>(".cursor-head");
const spark = find<SVGPathElement>(".spark");
const caret = find<SVGRectElement>(".caret");
const burst = find<SVGGElement>(".burst");
const face = find<SVGSVGElement>(".glance svg");
const gaze = find<SVGGElement>(".glance .look");
const eyes = find<SVGGElement>(".glance .eyes");
export const reduced = matchMedia("(prefers-reduced-motion: reduce)");
export const compact = matchMedia("(max-width: 1080px), (max-height: 700px)");

export const ease = (t: number) => t * t * (3 - 2 * t);
export const part = (t: number) => Math.max(0, Math.min(1, t));

// Keep the bottom routes outside the headline. Use the actual line bounds
// because narrow screens move the second file and Git into the top slot.
function route(target: HTMLElement) {
  const bounds = layer.getBoundingClientRect();
  const mark = face.getBoundingClientRect();
  const line = (target.querySelector(".line") ?? target).getBoundingClientRect();
  const x = mark.left + mark.width / 2 - bounds.left;
  const y = mark.top + mark.height / 2 - bounds.top;
  const below = line.top > mark.bottom;
  const side = line.left < mark.left + mark.width / 2 ? -1 : 1;
  const approachLeft = side > 0 || (compact.matches && target.classList.contains("cli"));
  const near = approachLeft ? line.left - 12 : line.right + 14;
  const end = { x: near - bounds.left, y: line.top + line.height / 2 - bounds.top };
  if (target.classList.contains("output")) {
    end.x = line.left - bounds.left + Math.min(110, line.width / 2);
    end.y = line.top - bounds.top - 14;
  } else if (end.x > bounds.width - 18) {
    end.x = line.left - bounds.left + line.width * .72;
    end.y = line.bottom - bounds.top + 10;
  }
  const above = line.bottom < mark.top && line.right > mark.left;
  const lift = Math.min(100, Math.abs(x - end.x) * (.18 + Math.random() * .16), y * .32);
  const lane = below ? x + side * bounds.width * .36 : end.x;
  const a = { x: below ? lane : x + (end.x - x) * .34, y: y - lift };
  const b = { x: lane, y: below ? y + (end.y - y) * .35 : end.y - lift * .6 };
  if (above) {
    a.x = end.x;
    b.y = end.y + (y - end.y) * .45;
  }
  const start = { x, y };

  function point(t: number): Point {
    const u = 1 - t;
    return {
      x: u ** 3 * x + 3 * u * u * t * a.x + 3 * u * t * t * b.x + t ** 3 * end.x,
      y: u ** 3 * y + 3 * u * u * t * a.y + 3 * u * t * t * b.y + t ** 3 * end.y,
    };
  }
  return { start, end, point, visible: line.width > 0 && bounds.width > 0 };
}

function place(element: Element, { x, y }: Point, scale: number) {
  element.setAttribute("transform", `translate(${x} ${y}) scale(${scale})`);
}

export function lookAt(dx: number, dy: number, amount: number, tilt = true) {
  const length = Math.max(1, Math.hypot(dx, dy));
  const x = (dx / length * 2.1 - 1) * amount;
  const y = (dy / length * 2.65 + 1.5) * amount;
  gaze.style.transform = `translate(${x}px, ${y}px)`;
  if (tilt && !reduced.matches) face.style.translate = `${x * 3}px ${y * 2}px`;
}

export function rest() {
  layer.removeAttribute("data-flying");
  gaze.style.removeProperty("transform");
  eyes.style.removeProperty("transform");
  face.style.removeProperty("translate");
}

export const arrival = 1020;
export const departure = 460;
const returning = 1800;
export const flightDuration = 2680;

export function launch(target: HTMLElement, mode: "spark" | "fizzle" = "spark") {
  rest();
  const { start, end, point, visible } = route(target);
  layer.toggleAttribute("data-flying", visible);
  const dx = end.x - start.x;
  const dy = end.y - start.y;
  const gentle = reduced.matches;
  const spread = gentle ? 15 : Math.min(38, Math.hypot(dx, dy) * .15);
  const fragments = Array.from(burst.children, (pixel, index) => {
    const angle = (index + Math.random() * .7) * Math.PI * 2 / burst.childElementCount;
    const distance = spread * (.4 + Math.random() * .6);
    return { pixel, x: Math.cos(angle) * distance, y: Math.sin(angle) * distance };
  });
  burst.setAttribute("transform", `translate(${end.x} ${end.y})`);
  burst.style.display = "none";

  function draw(time: number) {
    if (mode === "fizzle") {
      const t = part((time - departure) / 850);
      const stumble = Math.sin(t * Math.PI);
      const side = Math.sign(dx);
      place(head, {
        x: start.x + side * Math.min(150, start.x * .62) * (1 - (1 - t) ** 2),
        y: start.y - 42 * stumble + Math.min(48, start.y * .2) * t ** 2,
      }, part(t * 7) * (1 - t ** 3));
      spark.setAttribute("transform", `rotate(${side * 250 * t})`);
      caret.setAttribute("transform", "scale(0)");
      lookAt(dx, dy + 400 * t, ease(part(time / 300)), false);
      return;
    }
    const returningHome = time >= returning;
    const travel = returningHome
      ? 1 - part((time - returning) / 650)
      : part((time - departure) / (arrival - departure));
    const progress = returningHome || gentle ? ease(travel) : travel;
    const focus = ease(part(time / 300)) * (1 - ease(part((time - 2290) / 360)));
    const blink = Math.max(0, 1 - Math.abs(time - 2480) / 88);
    eyes.style.transform = `scaleY(${1 - blink * .9})`;
    lookAt(visible ? dx : -1, visible ? dy : 0, focus);
    if (!visible) return;

    const contact = ease(part((travel - .86) / .14));
    const spin = (dx < 0 ? -1 : 1) * (gentle ? 90 : 180) * travel;
    place(head, point(progress), part(travel * 8));
    spark.setAttribute("transform", `rotate(${spin}) scale(${(1 - contact) * (returningHome ? .5 : 1)})`);
    caret.setAttribute("transform", `scale(${contact})`);

    const ripple = part((time - arrival) / 360);
    if (ripple === 0 || ripple === 1) {
      burst.style.display = "none";
      return;
    }
    burst.style.display = "";
    const radius = 1 - (1 - ripple) ** 3;
    fragments.forEach(({ pixel, x, y }) => {
      place(pixel, { x: x * radius, y: y * radius }, 1 - ripple);
    });
  }
  return { draw, pan: visible ? Math.tanh(dx / 400) * .55 : 0, visible };
}
