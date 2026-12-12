type Cue = "launch" | "land" | "close" | "key" | "step" | "fizzle" | "pop";

export function createSound(button: HTMLElement) {
  let context: AudioContext | undefined;
  let output: GainNode | undefined;
  let enabled = false;
  let running = false;

  function setRunning(active: boolean) {
    running = active;
    if (context && output) {
      output.gain.setTargetAtTime(active && enabled ? 1 : 0, context.currentTime, .006);
    }
  }

  function play(cue: Cue, pan = 0) {
    if (!running || !enabled || context?.state !== "running" || !output) return;
    const audio = context;
    const channel = new StereoPannerNode(audio, { pan });
    channel.connect(output);

    // Let each note decay to silence before stopping its oscillator.
    function note(hz: number, endHz: number, duration: number, volume: number, delay = 0) {
      const start = audio.currentTime + delay;
      const tone = new OscillatorNode(audio, { type: "sine", frequency: hz });
      const envelope = audio.createGain();
      tone.frequency.exponentialRampToValueAtTime(endHz, start + duration);
      envelope.gain.setValueAtTime(0, start);
      envelope.gain.linearRampToValueAtTime(volume, start + .004);
      envelope.gain.exponentialRampToValueAtTime(.0001, start + duration);
      tone.connect(envelope).connect(channel);
      tone.start(start);
      tone.stop(start + duration);
    }

    switch (cue) {
      case "launch":
        note(880, 165, .16, .085);
        note(392, 98, .09, .09);
        break;
      case "land":
        note(784, 784, .14, .075);
        note(1175, 1175, .11, .04, .016);
        break;
      case "close":
        note(659, 659, .18, .07);
        note(988, 988, .24, .065, .065);
        break;
      case "key":
        note(460 + Math.random() * 110, 150, .032, .055);
        break;
      case "step":
        note(196 + Math.random() * 36, 90, .064, .052);
        break;
      case "fizzle":
        note(660, 82, .44, .08);
        note(156, 68, .18, .07, .42);
        break;
      case "pop":
        note(196, 587, .12, .07);
        note(294, 784, .1, .055, .1);
        break;
    }
  }

  // Browsers require a user gesture before an audio context can start.
  button.hidden = !window.AudioContext || !window.StereoPannerNode;
  button.addEventListener("click", async () => {
    if (enabled) {
      enabled = false;
      setRunning(running);
    } else {
      try {
        context ??= new AudioContext({ latencyHint: "interactive" });
        if (!output) {
          output = context.createGain();
          output.connect(context.destination);
        }
        await context.resume();
        enabled = true;
        setRunning(running);
        play("land");
      } catch {
        button.title = "Audio unavailable";
        return;
      }
    }
    button.setAttribute("aria-pressed", String(enabled));
    button.title = enabled ? "Mute sound" : "Enable sound";
  });
  return { play, setRunning };
}
