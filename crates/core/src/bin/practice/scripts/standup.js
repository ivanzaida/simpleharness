import { chat, you } from "app";

export default async function () {
  const done = await you.ask("What did you do yesterday?");
  const next = await you.choose("What comes next?", ["The harbour", { label: "The islands", about: "B1 and B2" }, "Nothing"]);
  if (done === null || next === null) return;
  chat.fill(`Yesterday: ${done}\nToday: ${next}`);
  you.tell("It is in the message box. Send it when it is right.");
}
