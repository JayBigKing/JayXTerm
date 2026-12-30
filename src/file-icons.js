import { icon } from "./icons.js";

const extensions = {
  text: "txt md markdown rst log csv tsv nfo",
  code: "c h cc cpp cxx hpp hxx cs java class py pyw js jsx mjs cjs ts tsx go rs rb php phtml lua pl swift kt kts vue svelte html htm css scss less r ex exs scala asm s",
  shell: "sh bash zsh fish ksh bat cmd ps1 psm1 exe com appimage",
  config: "json jsonc yaml yml toml ini conf cfg config env xml properties service socket target desktop lock",
  image: "png jpg jpeg gif svg webp ico bmp tiff tif avif heic",
  archive: "zip tar gz tgz bz2 tbz2 xz txz zst zstd 7z rar deb rpm jar war",
  pdf: "pdf",
  database: "sql db sqlite sqlite3 db3",
  media: "mp3 wav flac ogg aac m4a mp4 mkv mov avi webm",
};
const byExtension = new Map(Object.entries(extensions).flatMap(([kind, names]) => names.split(" ").map(name => [name, kind])));
const labels = { folder: "文件夹", text: "文本文件", code: "代码文件", shell: "脚本或程序", config: "配置文件", image: "图片", archive: "压缩包", pdf: "PDF 文档", database: "数据库或 SQL", media: "音视频", link: "符号链接", file: "文件" };

export function fileIcon(file) {
  const name = file.name.toLowerCase();
  let kind = file.symlink ? "link" : file.directory ? "folder" : byExtension.get(name.split(".").at(-1)) || "file";
  if (kind === "file") {
    if (/^(readme|license|licence|changelog|notice|authors|copying)(\.|$)/.test(name)) kind = "text";
    else if (/^(dockerfile|makefile|cmakelists\.txt|\.bashrc|\.zshrc|\.profile)$/.test(name)) kind = "shell";
    else if (/^(\.gitignore|\.gitattributes|\.dockerignore|\.editorconfig|\.env)(\.|$)/.test(name)) kind = "config";
  }
  const wrapper = document.createElement("span");
  wrapper.className = "file-icon";
  wrapper.dataset.fileKind = kind;
  wrapper.title = labels[kind];
  wrapper.append(icon(kind));
  return wrapper;
}
