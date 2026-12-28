import { project, show, store } from "app";

export const manifest = {
  api: 1,
  when: { agents: true },
  description: "Counts the lines of code, and how many are new",
  uses: { project: { read: ["src/**", "tests/**"] } },
};

export default async function () {
  let lines = 0;
  for (const file of await project.find("**/*.rs")) {
    lines += (await project.read(file)).split("\n").length;
  }
  const before = (await store.get(project.folder)) ?? lines;
  await store.set(project.folder, lines);
  show(`${lines} lines, ${lines - before} more than the last time.`);
}
