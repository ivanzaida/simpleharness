import { args, show } from "app";

export const manifest = {
  api: 1,
  description: "Shows a picture of the harbour, its file, and what is known of it",
  input: "a picture of the project",
  uses: { project: { read: ["*.png"] } },
};

export default function () {
  const file = args.text || "harbour.png";
  show({ image: file });
  show(file);
  return {
    markdown: `**${file}** hangs in the *waiting room*.

| Route | Leaves |
|---|---|
| A1 | 07:40 |
| A2 | 08:15 |

All times are in \`timetables/harbour.csv\`.`,
  };
}
