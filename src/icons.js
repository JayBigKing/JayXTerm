// All icons use the same 20 × 20 grid. Keep transfer arrows clear of the baseline.
const page = "M4 2h7l5 5v11H4ZM11 2v5h5";
const screen = "M4 3.5h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2Z";
const baseline = "M3 17H17";
const drawings = {
  download: "M10 2.5V13M5.5 8.5 10 13l4.5-4.5" + baseline,
  upload: "M10 13V2.5M5.5 7 10 2.5 14.5 7" + baseline,
  grip: "M7.5 5h.1M12.5 5h.1M7.5 10h.1M12.5 10h.1M7.5 15h.1M12.5 15h.1",
  sync: "M3 6h14m-3-3 3 3-3 3M17 14H3m3-3-3 3 3 3",
  back: "M17 10H3m6-6-6 6 6 6",
  forward: "M3 10h14m-6-6 6 6-6 6",
  up: "M10 17V3m-6 6 6-6 6 6",
  home: "M2 9l8-7 8 7M4 8v9h4v-6h4v6h4V8",
  down: "M10 3v14m-6-6 6 6 6-6",
  enter: "M17 4v6a2 2 0 0 1-2 2H3m4-4-4 4 4 4",
  refresh: "M16.5 7A7 7 0 1 0 17 12M16.5 2.5V7H12",
  pin: "M11 2l7 7M12 3 7 7H4L3 8l9 9 1-1v-3l4-5M7.5 12.5 3 17",
  quick: "M10 2l2.5 5.1 5.6.8-4 4 .9 5.6-5-2.6-5 2.6.9-5.6-4-4 5.6-.8Z",
  edit: "M3 17l1-4L14.5 2.5l3 3L7 16ZM12 5l3 3",
  trash: "M3 5h14M8 5V2.5h4V5M5 5l1 12.5h8L15 5M8.5 8.5V14m3 0V8.5",
  close: "M4.5 4.5l11 11M15.5 4.5l-11 11",
  plus: "M10 3v14M3 10h14",
  check: "m3 10 4.5 4.5L17 5",
  more: "M4 10h.1M10 10h.1M16 10h.1",
  chevronLeft: "m12 5-5 5 5 5",
  chevronRight: "m8 5 5 5-5 5",
  chevronDown: "m5 7.5 5 5 5-5",
  search: "M14 8.5a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0ZM12.5 12.5 17 17",
  split: screen + "M10 3.5v13",
  settings: "M2.5 6H5m4 0h8.5m-15 8H11m4 0h2.5M9 6a2 2 0 1 1-4 0 2 2 0 1 1 4 0ZM15 14a2 2 0 1 1-4 0 2 2 0 1 1 4 0Z",
  server: "M3 3h14v5.5H3ZM3 11.5h14V17H3ZM6 5.75h1M6 14.25h1",
  connect: "M11 3h5a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1h-5M2 10h10M8 6l4 4-4 4",

  folder: "M2 5a1.5 1.5 0 0 1 1.5-1.5H8l2.5 2.5h6A1.5 1.5 0 0 1 18 7.5V15a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 2 15Z",
  file: page,
  text: page + "M7 10h6m-6 4h4",
  code: "M6 5.5 2 10l4 4.5m8-9 4 4.5-4 4.5M12 3 8 17",
  shell: screen + "M5.5 7.5 8 10l-2.5 2.5M11 12.5h3.5",
  config: "M3 5h14M3 10h14M3 15h14M7 3v4M13 8v4M8 13v4",
  image: "M3 3h14v14H3ZM3 14l4-5 4 4 2-2 4 4M13 7a1 1 0 1 1-2 0 1 1 0 1 1 2 0Z",
  archive: "M4 2h12v16H4ZM9 2v3h2v3H9v3h2v4H8v-4h1",
  pdf: page + "M6.5 15c2-2 4-8 2-8-1.5 0 1 7 4.5 7 2 0-.5-4-6.5 1Z",
  database: "M3 5a7 3 0 1 1 14 0 7 3 0 1 1-14 0v10a7 3 0 0 0 14 0V5M3 10a7 3 0 0 0 14 0",
  media: "M3 3h14v14H3ZM8 6.5l5.5 3.5L8 13.5Z",
  link: "M7.5 12.5l5-5M8 6l2-2a4.25 4.25 0 0 1 6 6l-2 2M6 8l-2 2a4.25 4.25 0 0 0 6 6l2-2",
};

export function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");
  svg.dataset.icon = name;
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", drawings[name]);
  svg.append(path);
  return svg;
}
