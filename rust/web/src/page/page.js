// The list of clips, and what can be done with them.
"use strict";

const $ = (id) => document.getElementById(id);
const nameOf = (clip) => clip.file.replace(/\.[^.]*$/, "");
const pathOf = (kind, clip) => `/${kind}/${encodeURIComponent(clip.file)}`;
const pause = (seconds) => new Promise((resolve) => setTimeout(resolve, seconds * 1000));
const count = (number, what) => `${number} ${what}${number === 1 ? "" : "s"}`;

let clips = [];
let status = {};
let newestFirst = true;
let isPicking = false;
let isLoaded = false;
let open = null; // The clip that is shown.
let message = ""; // About the downloads.
const picked = new Set(); // Names of files.
const lengths = new Map(); // Seconds, by file and size.
const player = new Player($("video"), (text) => ($("clip-problem").textContent = text));

const keyOf = (clip) => `${clip.file} ${clip.size} ${clip.time}`;

function size(bytes) {
  const megabytes = bytes / 1048576;
  return megabytes < 1000 ? `${Math.max(1, Math.round(megabytes))} MB` : `${(megabytes / 1024).toFixed(1)} GB`;
}

function time(seconds) {
  const all = Math.round(seconds);
  return `${Math.floor(all / 60)}:${String(all % 60).padStart(2, "0")}`;
}

function facts(clip) {
  const seconds = lengths.get(keyOf(clip));
  return (seconds ? time(seconds) + ", " : "") + size(clip.size);
}

async function ask(path, options) {
  let answer;
  try {
    answer = await fetch(path, { ...options, headers: { "X-Goggles": "1" } });
  } catch {
    throw new Error("The goggles do not answer");
  }
  const data = await answer.json();
  if (!answer.ok) throw new Error(data.error);
  return data;
}

// ------------------------------------------------------------------- the list

const isBlocked = () => Boolean(status.recording || status.busy || !status.card);

function show() {
  // Keep the keyboard where it was.
  const focused = document.activeElement?.dataset?.file;
  const shown = newestFirst ? clips : [...clips].reverse();
  $("clips").replaceChildren(...shown.map(card));
  if (focused) [...$("clips").children].find((card) => card.dataset.file === focused)?.focus();
  $("count").textContent = isLoaded ? count(clips.length, "clip") : "";
  $("order").textContent = newestFirst ? "Newest first" : "Oldest first";
  $("pick").textContent = isPicking ? "Done" : "Select";
  showStatus();
}

function card(clip) {
  const card = document.createElement("button");
  card.className = "clip";
  card.dataset.file = clip.file;
  if (isPicking) card.setAttribute("aria-pressed", picked.has(clip.file));
  const picture = document.createElement("img");
  picture.alt = "";
  picture.loading = "lazy";
  picture.src = `${pathOf("picture", clip)}?${clip.size}-${clip.time}`;
  picture.onerror = () => picture.replaceWith(document.createElement("i"));
  const name = document.createElement("b");
  name.textContent = nameOf(clip);
  const about = document.createElement("small");
  about.textContent = facts(clip);
  card.append(picture, name, about);
  card.onclick = () => {
    if (!isPicking) return openClip(clip);
    if (!picked.delete(clip.file)) picked.add(clip.file);
    card.setAttribute("aria-pressed", picked.has(clip.file));
    showPicked();
  };
  return card;
}

function showPicked() {
  const files = clips.filter((clip) => picked.has(clip.file));
  $("bar").hidden = !isPicking;
  $("picked").textContent = files.length
    ? `${files.length} selected, ${size(files.reduce((sum, clip) => sum + clip.size, 0))}`
    : "Choose clips";
  for (const id of ["save-all", "delete-all"]) $(id).disabled = !files.length || isBlocked();
  for (const id of ["save", "rename", "delete"]) $(id).disabled = isBlocked();
}

function showStatus() {
  let text = message;
  if (status.lost) text = "The goggles do not answer. Are they on, and in this network?";
  else if (status.recording) text = "The goggles are recording. Clips can be used again when they stop.";
  else if (status.busy) text = "The goggles are working on the SD card.";
  else if (status.card === false) text = "There is no SD card with clips in the goggles.";
  else if (isLoaded && !clips.length) text = "There are no clips on the SD card.";
  if ($("notice").textContent !== text) $("notice").textContent = text;
  $("notice").hidden = !text;
  $("link").textContent = status.lost ? "No connection" : status.recording ? "Recording" : "Connected";
  $("name").textContent = status.name || location.hostname;
  $("space").textContent = status.size ? `SD ${(status.free / 1024).toFixed(1)} GB free` : "No SD Card";
  showPicked();
}

async function loadClips() {
  clips = await ask("/api/clips");
  isLoaded = true;
  const files = new Set(clips.map((clip) => clip.file));
  for (const file of picked) if (!files.has(file)) picked.delete(file);
  show();
}

// One after the other, so that the goggles stay quick.
let isMeasuring = false;
async function measure() {
  if (isMeasuring) return;
  isMeasuring = true;
  const isNew = (clip) => !lengths.has(keyOf(clip));
  for (let clip; !isBlocked() && !status.lost && (clip = clips.find(isNew)); ) {
    try {
      lengths.set(keyOf(clip), (await ask(pathOf("about", clip))).seconds);
    } catch {
      if (!(await look())) break;
      if (!isBlocked()) lengths.set(keyOf(clip), 0); // Damaged.
    }
    for (const card of $("clips").children) {
      if (card.dataset.file === clip.file) card.querySelector("small").textContent = facts(clip);
    }
    if (open && keyOf(open) === keyOf(clip)) $("clip-facts").textContent = facts(clip);
  }
  isMeasuring = false;
}

// What the goggles are doing. False if they do not answer.
async function look() {
  const before = status;
  try {
    status = await ask("/api/status");
  } catch {
    status = { ...before, lost: true };
  }
  const isBack = before.lost && !status.lost;
  const hasChanged = before.recording !== status.recording || before.card !== status.card || before.busy !== status.busy;
  if (!status.lost && (isBack || hasChanged || !isLoaded)) await loadClips().catch(() => {});
  showStatus();
  return !status.lost;
}

async function keepLooking() {
  for (;;) {
    if (!document.hidden) {
      await look();
      measure();
    }
    await pause(3);
  }
}

// -------------------------------------------------------------------- one clip

async function openClip(clip) {
  open = clip;
  player.stop();
  $("clip-name").textContent = nameOf(clip);
  $("clip-facts").textContent = facts(clip);
  $("clip-problem").textContent = "";
  showPicked();
  if (!$("clip").open) $("clip").showModal();
  try {
    if (!lengths.get(keyOf(clip))) lengths.set(keyOf(clip), (await ask(pathOf("about", clip))).seconds);
  } catch (e) {
    if (open === clip) $("clip-problem").textContent = e.message;
    return;
  }
  if (open !== clip) return;
  $("clip-facts").textContent = facts(clip);
  player.open(clip, lengths.get(keyOf(clip)));
}

$("clip").addEventListener("close", () => {
  if ($("clip").open) return; // Another clip is there already.
  open = null;
  player.stop();
});
$("close").onclick = () => $("clip").close();

// ----------------------------------------------------------------- what to change

// `act` gets what was typed, and says with an error what is wrong with it.
function question({ title, text = "", yes, name, act }) {
  $("question-title").textContent = title;
  $("question-text").textContent = text;
  $("question-problem").textContent = "";
  $("yes").textContent = yes;
  $("yes").disabled = false;
  const input = $("new-name");
  input.hidden = name === undefined;
  input.value = name ?? "";
  $("form").onsubmit = async (event) => {
    event.preventDefault();
    $("yes").disabled = true;
    try {
      await act(input.value.trim().replace(/\s+/g, "_"));
      $("question").close();
    } catch (e) {
      $("question-problem").textContent = e.message;
    }
    $("yes").disabled = false;
  };
  $("question").showModal();
  (input.hidden ? $("no") : input).focus();
  if (!input.hidden) input.select();
}
$("no").onclick = () => $("question").close();

function askDelete(files) {
  question({
    title: files.length === 1 ? "Delete recording?" : `Delete ${files.length} recordings?`,
    text: `${files.map(nameOf).join(", ")}. This cannot be undone.`,
    yes: "Delete",
    act: async () => {
      // An open file would be read while it goes.
      if (open) $("clip").close();
      try {
        for (const clip of files) {
          await ask(`/api/delete?file=${encodeURIComponent(clip.file)}`, { method: "POST" });
          picked.delete(clip.file);
        }
      } finally {
        await loadClips().catch(() => {});
        look();
      }
      setPicking(false);
    },
  });
}

$("delete").onclick = () => askDelete([open]);
$("rename").onclick = () => {
  const clip = open;
  question({
    title: "Rename recording",
    name: nameOf(clip),
    yes: "Rename",
    act: async (name) => {
      const query = `file=${encodeURIComponent(clip.file)}&to=${encodeURIComponent(name)}`;
      const { file } = await ask(`/api/rename?${query}`, { method: "POST" });
      const seconds = lengths.get(keyOf(clip));
      await loadClips();
      const renamed = clips.find((other) => other.file === file);
      if (!renamed) return;
      if (seconds) lengths.set(keyOf(renamed), seconds);
      show();
      if (open) openClip(renamed);
    },
  });
};

// ------------------------------------------------------------------- downloads

function save(clip) {
  const link = document.createElement("a");
  link.href = `${pathOf("file", clip)}?save=1`;
  link.download = clip.file;
  link.click();
}

function tell(text) {
  message = text;
  showStatus();
}

// One at a time. The goggles know when one is over, as the browser does not say.
let isSaving = false;
async function saveAll(files) {
  isSaving = true;
  for (const [i, clip] of files.entries()) {
    tell(`Downloading ${i + 1} of ${files.length}: ${nameOf(clip)}. Keep this page open.`);
    save(clip);
    // It takes a moment to begin, and longer if the browser asks first.
    for (let wait = 0; wait < 15 && !status.downloads; wait++) await pause(1), await look();
    while (status.downloads || status.lost) await pause(1), await look();
  }
  isSaving = false;
  tell("");
}

$("save").onclick = () => save(open);
$("save-all").onclick = () => {
  const files = clips.filter((clip) => picked.has(clip.file));
  setPicking(false);
  if (files.length === 1) save(files[0]);
  else if (!isSaving) saveAll(files);
};
$("delete-all").onclick = () => askDelete(clips.filter((clip) => picked.has(clip.file)));

function setPicking(on) {
  isPicking = on;
  picked.clear();
  show();
}
$("pick").onclick = () => setPicking(!isPicking);
$("order").onclick = () => {
  newestFirst = !newestFirst;
  show();
};
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) look().then(() => loadClips().catch(() => {}));
});
keepLooking();
