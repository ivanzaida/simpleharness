import { project, show } from "app";

export const manifest = {
  api: 1,
  description: "Builds the site, and has forgotten to say with what",
  uses: { project: { run: ["git status"] } },
};

export default async function () {
  const { output } = await project.run("git", ["status", "--short"]);
  show(output || "Nothing has changed.");
  await project.run("npm", ["run", "build"]);
}
