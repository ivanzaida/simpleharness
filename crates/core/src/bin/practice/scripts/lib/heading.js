export function heading(version) {
  return `## ${version}, ${new Date().toISOString().slice(0, 10)}`;
}
