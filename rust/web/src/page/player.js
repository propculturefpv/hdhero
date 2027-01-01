// Plays a clip in a <video>. Browsers play .mp4 by themselves. The goggles turn a .ts
// clip into pieces of MP4 on the way, from any second that we ask for.
"use strict";

class Player {
  // `tell` gets a text when something is wrong, or an empty one.
  constructor(video, tell) {
    this.video = video;
    this.tell = tell;
    this.run = 0;
    for (const event of ["seeking", "timeupdate", "waiting", "play"]) {
      video.addEventListener(event, () => this.wake());
    }
    video.addEventListener("error", () => {
      if (this.run && video.getAttribute("src")) this.fail();
    });
  }

  fail() {
    this.stop();
    this.tell("This browser cannot play this clip. Download it and open it with VLC.");
  }

  stop() {
    this.run = 0;
    this.load?.abort();
    this.load = this.source = this.buffer = null;
    this.video.pause();
    this.video.removeAttribute("src");
    this.video.load();
    if (this.url) URL.revokeObjectURL(this.url);
    this.url = null;
  }

  open(clip, seconds) {
    this.stop();
    this.tell("");
    const run = (this.run = Date.now() + Math.random());
    if (!/\.ts$/i.test(clip.file)) {
      this.video.src = "/file/" + encodeURIComponent(clip.file);
      return;
    }
    // iPhones have only the second one.
    const Source = window.MediaSource || window.ManagedMediaSource;
    if (!Source) return this.fail();
    const source = (this.source = new Source());
    this.video.disableRemotePlayback = true; // The second one wants this.
    this.clip = clip;
    this.seconds = seconds;
    this.end = false;
    source.addEventListener("sourceopen", () => {
      if (this.run === run && !this.buffer && !this.load) {
        if (seconds) source.duration = seconds;
        this.fetch(run, 0);
      }
    }, { once: true });
    this.video.src = this.url = URL.createObjectURL(source);
  }

  // How many seconds are there from this time on. -1: not even this one.
  ahead(time) {
    const ranges = this.buffer?.buffered;
    for (let i = 0; i < (ranges?.length ?? 0); i++) {
      // Sound and pictures do not begin at exactly the same time.
      if (time >= ranges.start(i) - 0.3 && time < ranges.end(i)) return ranges.end(i) - time;
    }
    return -1;
  }

  // Go on loading if that is needed.
  wake() {
    if (!this.run || !this.source || !this.buffer) return;
    const time = this.video.currentTime;
    const ahead = this.ahead(time);
    this.resume?.();
    const isAtEnd = this.seconds && time >= this.seconds - 0.5;
    if (isAtEnd || (this.load && time >= this.from - 2 && time < this.reached() + 3)) return;
    if (ahead < 0) this.fetch(this.run, time);
    else if (!this.load && !this.end && ahead < 10) this.fetch(this.run, time + ahead);
  }

  // Where the piece that is loading now has come to.
  reached() {
    const ranges = this.buffer.buffered;
    for (let i = 0; i < ranges.length; i++) {
      if (ranges.start(i) <= this.from + 2 && ranges.end(i) > this.from) return ranges.end(i);
    }
    return this.from;
  }

  done() {
    return new Promise((resolve, reject) => {
      this.buffer.addEventListener("updateend", resolve, { once: true });
      this.buffer.addEventListener("error", () => reject(new TypeError("not playable")), { once: true });
    });
  }

  async fetch(run, from) {
    this.load?.abort();
    const load = (this.load = new AbortController());
    const isOld = () => this.run !== run || this.load !== load;
    this.from = from;
    this.end = false;
    try {
      const answer = await fetch(`/play/${encodeURIComponent(this.clip.file)}?from=${from}`, { signal: load.signal });
      if (isOld()) return;
      if (!answer.ok) throw new Error((await answer.json()).error);
      const kind = answer.headers.get("content-type");
      if (!this.buffer) {
        const Source = this.source.constructor;
        if (!Source.isTypeSupported(kind)) return this.fail();
        this.buffer = this.source.addSourceBuffer(kind);
      } else {
        // What was half done belongs to the old place.
        while (this.buffer.updating) await this.done();
        if (isOld()) return;
        if (this.source.readyState !== "open") this.buffer.timestampOffset = 0; // Opens it.
        this.buffer.abort();
      }
      const reader = answer.body.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (isOld()) return;
        if (done) break;
        await this.add(value, isOld);
        if (isOld()) return;
        this.skipToStart();
        // Do not load all of a long clip at once.
        while (this.ahead(this.video.currentTime) > 20) {
          await new Promise((resolve) => (this.resume = resolve));
          if (isOld()) return;
        }
      }
      this.end = true;
      this.load = null;
      if (this.source.readyState === "open") this.source.endOfStream();
    } catch (e) {
      if (isOld()) return;
      this.load = null;
      if (e instanceof TypeError && this.video.error) return this.fail();
      // The goggles began to record, or the network has gone. What is there still plays.
      if (this.ahead(this.video.currentTime) < 1) {
        this.video.pause();
        this.tell(e instanceof TypeError ? "The goggles do not answer. Press play to try again." : e.message);
      }
    }
  }

  async add(data, isOld) {
    for (;;) {
      try {
        this.buffer.appendBuffer(data);
        await this.done();
        this.tell("");
        return;
      } catch (e) {
        if (e.name !== "QuotaExceededError") throw e;
        // The browser wants no more. Forget what was shown, and wait until more was.
        const time = this.video.currentTime;
        if (this.buffer.buffered.length && this.buffer.buffered.start(0) < time - 5) {
          this.buffer.remove(0, time - 4);
          await this.done();
        } else {
          await new Promise((resolve) => (this.resume = resolve));
        }
        if (isOld()) return;
      }
    }
  }

  // The first picture can be a little later than where we are.
  skipToStart() {
    const time = this.video.currentTime;
    if (this.ahead(time) >= 0) return;
    const ranges = this.buffer.buffered;
    for (let i = 0; i < ranges.length; i++) {
      const start = ranges.start(i);
      if (start > time && start < time + 5) {
        this.video.currentTime = start + 0.01;
        return;
      }
    }
  }
}
