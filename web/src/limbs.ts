import { ease, find } from "./flight";

// Coordinates are relative to the centre of Glance's 32-unit face.
const legs = find<SVGGElement>(".legs");
const feet = [find<SVGPathElement>(".foot-l"), find<SVGPathElement>(".foot-r")];
const parcel = find<SVGGElement>(".parcel");
const rays = find<SVGPathElement>(".click-rays");
const sweat = find<SVGPathElement>(".sweat");

const mix = (a: number, b: number, t: number) => a + (b - a) * t;

// Accelerate into the walk, then keep a steady pace between footfalls.
export function travel(t: number): number {
  const ramp = .16;
  const edge = Math.min(t, 1 - t);
  if (edge < ramp) {
    const distance = edge ** 2 / (2 * ramp * (1 - ramp));
    return t < .5 ? distance : 1 - distance;
  }
  return (t - ramp / 2) / (1 - ramp);
}

type Gait = {
  progress: number; steps: number; dx: number; dy: number;
  lift: number; sway: number; tilt: number; jump: number; stride: number;
};

// Keep short steps planted. On steep routes, let the feet follow the slope
// rather than stretching one leg the full distance between lines.
function reach(distance: number, limit: number) {
  const excess = Math.abs(distance) - limit;
  return excess <= 0 ? distance : Math.sign(distance) * (limit + 2 * Math.tanh(excess / 2));
}

export function step(height: number, gait?: Gait) {
  legs.setAttribute("transform", `translate(0 11) scale(1 ${height}) translate(0 -11)`);
  feet.forEach((foot, index) => {
    const side = index ? 1 : -1;
    const hip = side * 7.5;
    let ankle = side * 9.5;
    let sole = 27;
    let bend = side * 1.5;
    let curl = .4;
    if (gait) {
      const { progress, steps, dx, dy, lift, sway, tilt, jump, stride } = gait;
      const beat = progress * steps;
      const n = Math.min(steps - 1, Math.floor(beat));
      const t = beat - n;
      const moving = index === n % 2;
      const swing = moving ? Math.sin(t * Math.PI) ** 2 * (.6 + .4 * stride) * (1 - jump) : 0;
      // Each foot holds its landing point while the body passes over it.
      // The first and last steps bring both feet together at the stop.
      const contact = (beat: number) => beat <= .5 ? 0 : beat >= steps - .5 ? 1 : travel(beat / steps);
      const landing = moving
        ? mix(contact(n - .5), contact(n + 1.5), ease(t))
        : contact(n + .5);
      const offset = (landing - travel(progress)) * (1 - jump);
      const angle = tilt * Math.PI / 180;
      const x = ankle + reach(dx * offset, 5.4) - sway;
      const y = sole + reach(dy * offset, 1.4) + lift - 4.4 * swing - jump * (3 + side);
      ankle = x * Math.cos(angle) + y * Math.sin(angle);
      sole = y * Math.cos(angle) - x * Math.sin(angle);
      bend += Math.sign(dx) * (stride * .9 + swing * 4.6) + side * jump * 2.4;
      curl += swing * 1.2 + jump;
    }

    // Both curves share a tangent where the shin rolls into the foot.
    const heel = ankle + bend * .45;
    foot.setAttribute("d", `M${hip} 11
      C${hip + bend} 15 ${heel} ${sole - 6} ${ankle} ${sole - 2.4}
      C${ankle - bend * .3} ${sole} ${ankle + side * 1.7} ${sole + .4} ${ankle + side * 4.5} ${sole - curl}`);
  });
}

// The thumb closes across the palm. The other fingers curl from the
// little finger inwards, leaving the index finger free to guide the cursor.
type Curve = [number, number, number, number, number, number];
type Finger = [knuckle: string, open: Curve, closed: Curve, delay: number];
const digits: Finger[] = [
  ["1.1 -1", [1.1, -2.4, 1.6, -3.35, 2.48, -3.98], [1.4, -2.6, 3.3, -2.8, 4.45, -1.6], .12],
  ["3 -1.55", [4, -1.85, 5.19, -2.4, 6, -2.46], [4.1, -1.95, 4.8, -1.48, 4.63, -.9], .16],
  ["3.2 -.48", [4.28, -.49, 5.78, -.84, 6.75, -.64], [4.52, -.75, 4.85, -.39, 4.35, .08], .1],
  ["3.1 .57", [4.16, .79, 5.41, 1.06, 6.08, 1.38], [4.2, .4, 4.51, .87, 4.07, 1.28], .05],
  ["2.7 1.46", [3.42, 1.77, 4.36, 2.52, 4.83, 3.05], [3.55, 1.45, 4.06, 2, 3.45, 2.24], 0],
];

function handShape(grip: number) {
  return digits.map(([start, open, closed, delay]) => {
    const curl = ease(Math.max(0, (grip - delay) / (1 - delay)));
    const curve = open.map((value, i) => mix(value, closed[i], curl));
    return `M${start}C${curve.join(" ")}`;
  }).join("");
}

function arm(side: "left" | "right") {
  const selector = `.arm-${side}`;
  const group = find<SVGGElement>(selector);
  const sleeve = find<SVGPathElement>(`${selector} .sleeve`);
  const hand = find<SVGGElement>(`${selector} .hand`);
  const fingers = find<SVGPathElement>(`${selector} .fingers`);
  const sign = side === "left" ? -1 : 1;
  let lastGrip: number | undefined;

  // Mirror the same joints about the face. The hand can rotate independently
  // so the cursor stays upright when Glance reaches above its head.
  return function draw(pose: ArmPose, scale: number, grip: number) {
    const [elbowX, elbowY, x, y, angle] = pose;
    group.setAttribute("transform", `scale(${sign} 1) translate(15 2) scale(${scale}) translate(-15 -2)`);
    const bowX = elbowX + .55 * (elbowX - (15 + x) / 2);
    const bowY = elbowY + .55 * (elbowY - (2 + y) / 2);
    sleeve.setAttribute("d", `M15 2Q${bowX} ${bowY} ${x} ${y}`);
    hand.setAttribute("transform", `translate(${x} ${y}) rotate(${angle})`);
    if (grip !== lastGrip) {
      fingers.setAttribute("d", handShape(grip));
      lastGrip = grip;
    }
  };
}

type ArmPose = [elbowX: number, elbowY: number, wristX: number, wristY: number, angle: number];
const left = arm("left");
const right = arm("right");
const relaxed: ArmPose = [21, 7, 21, 12, 88];

function blend(a: ArmPose, b: ArmPose, t: number): ArmPose {
  return [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t), mix(a[3], b[3], t), mix(a[4], b[4], t)];
}

export function recoverArms(grow: number, wipe: number, sweep: number, drop: number) {
  parcel.style.opacity = "0";
  rays.style.opacity = "0";
  sweat.setAttribute("transform", `translate(${17 + drop * 3} ${-12 + drop * 15}) rotate(-18) scale(${Math.sin(drop * Math.PI)})`);
  left(relaxed, grow, 0);
  const raised: ArmPose = [24, -12, 17 - sweep * 10, -14.5 - Math.sin(sweep * Math.PI), -164];
  const reach = blend(relaxed, raised, wipe);
  reach[2] += Math.sin(wipe * Math.PI) * 11;
  right(reach, grow, 0);
}

type Gesture = {
  phase: number; stride: number; facing: number; small: boolean;
  hold: number; press: number; release: number; jump: number; fold: number;
};

export function gesture({ phase, stride, facing, small, hold, press, release, jump, fold }: Gesture) {
  const swing = Math.sin(phase) * stride * facing * (1 - jump);
  const lag = Math.sin(phase - .52) * stride * facing * (1 - jump);
  const carrying: ArmPose = [21 + swing, 9 + swing, 23.7 + lag, 1 + lag * 1.6, lag * 7];
  const placing: ArmPose = small ? [24, -9, 14, -19.9, -90] : [23, 5, 27.7, 0, 0];
  const wrist = blend(carrying, placing, press);
  const arc = Math.sin(press * Math.PI);
  wrist[2] += small ? 5 * arc : 0;
  wrist[3] -= 2.4 * arc;
  const grip = hold * (1 - release);
  const lead = facing < 0 ? left : right;
  const other = facing < 0 ? right : left;
  const celebrate: ArmPose = [25, 0, 26, -11, -68];
  const free = blend([21 + swing * 2, 7, 21 + lag * 4, 12 - 2 * swing ** 2, 88 - lag * 23], celebrate, jump);
  const follow = blend(free, [22, 7, 27, 8, 50], press);
  const grasp = blend(free, wrist, hold);
  lead(grasp, 1 - fold, grip);
  other(follow, 1 - fold, 0);

  const angle = grasp[4] * Math.PI / 180;
  const x = facing * (grasp[2] + 5.6 * Math.cos(angle));
  const y = grasp[3] + 5.6 * Math.sin(angle);
  parcel.style.opacity = String(grip);
  parcel.setAttribute("transform", `translate(${x} ${y}) scale(${grip})`);
  rays.style.opacity = String(Math.sin(release * Math.PI));
  rays.setAttribute("transform", `translate(${x} ${y}) scale(${.6 + release})`);
}
