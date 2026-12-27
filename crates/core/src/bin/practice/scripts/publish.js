import { args, project, show } from "app";

export const manifest = {
  api: 1,
  description: "Would publish the timetable, with a secret of yours",
  input: "the version",
  uses: {
    secrets: { FERRY_API_KEY: "signs in to the server of the harbours" },
    project: { run: ["powershell", "sh"] },
  },
};

export default async function () {
  const secrets = ["FERRY_API_KEY"];
  const isWindows = project.folder.includes("\\");
  const { output } = isWindows
    ? await project.run("powershell", ["-NoProfile", "-Command", "\"The key is $env:FERRY_API_KEY\""], { secrets })
    : await project.run("sh", ["-c", "echo \"The key is $FERRY_API_KEY\""], { secrets });
  show(output.trim());
  show(`${args.text || "A version"} would be published now. This only practises.`);
}
