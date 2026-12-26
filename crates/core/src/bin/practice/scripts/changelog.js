import { args, chat, project, show, you } from "app";
import { heading } from "./lib/heading.js";

export const manifest = {
  api: 1,
  description: "Writes the changelog from what was committed",
  input: "a version",
  uses: {
    chat: "send",
    project: {
      read: ["Cargo.toml", "*.md"],
      write: ["CHANGELOG.md"],
      run: ["git log", "git tag"],
    },
  },
};

export default async function () {
  const version = args.text || (await you.ask("Which version is it?", { placeholder: "0.5.0" }));
  if (!version) return;
  const tags = await project.run("git", ["tag"]);
  if (tags.output.split("\n").includes(`v${version}`)) {
    if (!(await you.confirm(`v${version} is tagged already. Go on?`, { yes: "Go on" }))) return;
  }
  const { output } = await project.run("git", ["log", "--oneline", "-20"]);
  const reply = await chat.send(`Read what was done, and sum it up for ${version}:\n\n${output}`);
  if (reply.ended !== "done") {
    show(`The agent did not end its answer: ${reply.ended}.`);
    return;
  }
  let before = "";
  try {
    before = await project.read("CHANGELOG.md");
  } catch (error) {
    if (error.code !== "not-found") throw error;
  }
  await project.write("CHANGELOG.md", `${heading(version)}\n\n${reply.text}\n\n${before}`);
  show(`${version} is in CHANGELOG.md.`);
}
