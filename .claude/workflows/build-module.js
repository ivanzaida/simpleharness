export const meta = {
  name: 'build-module',
  description: 'Build the tasks of a module side by side, have each reviewed until nothing that matters is left, merge them, then test the whole and repair it',
  whenToUse: 'Once the module file is written and its ground is committed, in the worktree of the module. Takes the path of the module file.',
  phases: [
    { title: 'Read', detail: 'the module file, and whether its tasks can start' },
    { title: 'Build', detail: 'one implementer for each task, in a worktree of its own' },
    { title: 'Review', detail: 'a fresh reviewer for each branch; what it finds is fixed and looked at again, three times at most' },
    { title: 'Merge', detail: 'the approved branches into the one of the module, then check and the tests of what changed' },
    { title: 'Test', detail: 'the whole: tried as a person would, read for its seams and for its safety' },
  ],
}

// The path alone, nothing, or { file, tasks: [2, 3], atOnce: 4, branches: { 2: 'worktree-agent-1a2b' }, note: 'The database is at ...', merge: false, plan }.
// `tasks` are the only ones to work on, in this order, `atOnce` of them at a time, and a task that has a branch already is reviewed and not built again.
// With `merge: false` it ends once all are reviewed: the `approved` branches are for whoever has started it to merge and to test.
// With a `plan`, filled as PLAN below says, nobody reads the module file first: for whoever has just done so and has seen `check` pass.
const given = typeof args === 'string' ? { file: args } : args || {}

const ROUNDS = 3
const WITH = { model: 'opus', effort: 'xhigh' }

const text = { type: 'string' }
const texts = { type: 'array', items: text }
const number = { type: 'integer' }
const object = properties => ({ type: 'object', properties, required: Object.keys(properties) })
const list = properties => ({ type: 'array', items: object(properties) })
const about = (schema, description) => ({ ...schema, description })

const FINDING = {
  task: about(number, 'the task it belongs to, or 0 if it lies between several'),
  weight: { type: 'string', enum: ['must', 'should'], description: 'must: wrong, unsafe or missing from the brief. should: works, but will cost us' },
  where: about(text, 'file:line, or the steps that lead to it'),
  what: about(text, 'what happens with which input'),
  fix: about(text, 'what would mend it, as far as you see it'),
}
const PLAN = object({
  file: about(text, 'the path of the module file'),
  branch: about(text, 'the branch of this checkout'),
  commit: about(text, 'its last commit'),
  problems: about(texts, 'what keeps the tasks from starting; empty if nothing does'),
  tasks: about(
    list({ number, name: about(text, 'from the column Agent'), title: text, branch: about(text, 'with work on it already, else empty') }),
    'all that are not merged, also those that this run does not work on, in the order of the table',
  ),
  doneWhen: about(texts, 'the lines under "Done when" of the module'),
  frames: about(texts, 'the frames of designs/harness.pen that the module names'),
})
const WORK = {
  state: { type: 'string', enum: ['built', 'stopped'], description: 'built: all of it is done, committed, checked and tested' },
  why: about(text, 'if stopped: what is wrong with the brief or missing, and what you would do'),
  branch: about(text, 'yours, with the work on it'),
  worktree: about(text, 'its folder'),
  commit: about(text, 'the last one'),
  decided: about(texts, 'what you decided where the brief said nothing'),
  missing: about(texts, 'what is not done or not tested, and changes outside your files'),
}
const BUILT = object(WORK)
const FIXED = object({ ...WORK, answers: about(texts, 'one for each finding, in their order: what you did, or why it is wrong, with the code that shows it') })
const REVIEW = object({ commit: about(text, 'the last one of the branch that you looked at'), findings: about(list(FINDING), 'the worst first; none is a good result') })
const MERGED = object({
  stopped: about(text, 'why nothing could be merged, else empty'),
  merged: about({ type: 'array', items: number }, 'the numbers of those that are in now'),
  commit: about(text, 'the last one now'),
  passed: about(text, 'what check and the targeted tests said at the end'),
  solved: about(texts, 'each conflict in which you had to decide what the code does, and how'),
  trouble: about(list(FINDING), 'what fails now'),
})
const LOOKED = object({
  trouble: about(list(FINDING), 'the worst first; none is a good result'),
  worked: about(texts, 'what you saw working'),
  notTried: about(texts, 'what you could not try or read, and why'),
})

const said = findings => findings.map((it, at) => `${at + 1}. [${it.weight}] ${it.where}: ${it.what} Fix: ${it.fix}`).join('\n')

const toRead = () => {
  const only = given.tasks ? `This run works on no other tasks than these: ${given.tasks.join(', ') || 'none at all'}. List the others all the same: only a module without open tasks is whole.` : 'This run works on every task that is not merged.'
  const there = Object.entries(given.branches || {}).map(([task, branch]) => `task ${task} on \`${branch}\``)
  return `Read ${given.file ? `\`${given.file}\`` : 'the module file in `modules/` whose state is not done'} and look at this checkout. Change nothing.

${only}${there.length ? ` Built already: ${there.join(', ')}.` : ''}

A problem, each in one sentence, is:
- the checkout is on \`master\`, or not on the branch that the file names, or something in it is not committed;
- \`python scripts/dev.py check\` fails;
- one of the tasks that this run still has to build has no section, or its section does not say which files are its own and what has to be true in the end;
- two of those change the same file, and neither says so.
Whatever else you notice is none, and keeps nobody from starting.

A task may have been built already: \`git branch --no-merged\` lists what is not merged, and the commits of a task begin with "Task <number>:".`
}

const toBuild = job => `Build ${job.brief}

Begin with \`git merge ${plan.branch}\`; it changes nothing if your worktree starts there. Others build at the same time, each in a worktree of their own: ${
  job.others.map(other => `${other.number}, ${other.title}`).join('; ') || 'nobody'
}.

Begin the subject of each commit with "${job.mark}:". You cannot be asked anything afterwards, so everything that somebody has to know goes into the report.`

const toReview = (job, work, before) => `Review ${job.brief}

The branch is \`${work.branch}\`. What it changed is \`git diff ${plan.branch}...${work.branch}\`.${
  before
    ? `

It was reviewed before, at ${before.commit}. This was found:
${said(before.findings)}

And this is the answer to each:
${before.answers.map((answer, at) => `${at + 1}. ${answer}`).join('\n')}

Look whether that is so, and at what the fixes touched: \`git diff ${before.commit}..${work.branch}\`. Not at everything again. A finding that was turned down with a reason that holds is settled.`
    : ''
}`

const toFix = (job, work, seen) => `Somebody else has built ${job.brief}

It is on the branch \`${work.branch}\`. Begin with \`git merge ${work.branch}\`, so that yours has it, and go on there. A review found this:
${said(seen.findings)}

Fix each one, or say why it is wrong and name the code that shows it. Look whether the same mistake is somewhere else in this work. Then check, test and commit as after building; begin the subject of each commit with "${job.mark}:".`

const toMerge = ready => `Put together what was built for the module in \`${plan.file}\`, here in this checkout, on its branch \`${plan.branch}\`. If another branch is checked out or something is not committed, change nothing and say so in \`stopped\`. Never touch \`master\`, never push, never use force.

1. \`git merge --no-ff <branch>\` for each of these, in this order, with the message that stands behind it:
${ready.map(job => `   - ${job.number}: \`${job.branch}\`, "Merge ${job.mark.toLowerCase()}: ${job.title}"`).join('\n')}
   A conflict is solved from what both sides are for: read their sections, and leave in what each of them wants. If you cannot, leave that branch out with \`git merge --abort\` and name it in \`trouble\` as a must, with its name and what does not fit: whoever mends that begins with merging it.
2. Set the state of the tasks that are in to \`merged\` in the table of the file and commit that.
3. \`python scripts/dev.py check\`, then \`python scripts/dev.py test <filter>\` for only the tests that cover what the merged tasks changed or created. Do not run the whole suite unless the user asks. A build may have to wait for others: give it ten minutes. What fails belongs in \`trouble\` as a must, with the task it comes from. Mend only what the merge itself has broken, such as an import that is there twice. A test that fails once and then passes has failed.`

const LOOKS = [
  {
    name: 'try',
    agentType: 'tester',
    ask: () => `Try the module in \`${plan.file}\`, which is merged in this checkout. \`check\` and the targeted tests have just passed, so leave those out and begin with the lines:
${plan.doneWhen.map(line => `- ${line}`).join('\n')}
${plan.frames.length ? `The window has to look like these frames: ${plan.frames.join(', ')}.` : 'It changes nothing in the window.'}

Then try what a person would do that nobody has thought of. A line that does not work is a must.`,
  },
  {
    name: 'seams',
    agentType: 'reviewer',
    ask: solved => `Read all that the module in \`${plan.file}\` changes, \`git diff master...HEAD\`. Each task was reviewed on its own. You look for what those reviews could not see:
- two tasks that do the same thing twice, or each in its own way;
- one that relies on something that another has changed;
- what the file asks of every task and one of them does not do;
- a line of "Done when" that no task takes care of.${solved.length ? `\n\nIn these conflicts somebody had to decide what the code does, so look at them first:\n${solved.map(line => `- ${line}`).join('\n')}` : ''}`,
  },
  {
    name: 'safety',
    agentType: 'reviewer',
    ask: () => `Read all that the module in \`${plan.file}\` changes, \`git diff master...HEAD\`, as somebody who wants to do harm. A model, a file in the project, a web page and an MCP server are all in the hands of strangers. Look for what they can bring about that the person was not asked about or was shown differently: a way around the approval, the log or the project folder; something that another program runs later; a key or a text of the person in a log, an error or a request. Show each one: name the input and follow it to the wrong result.`,
  },
]

const again = (before, from) => `

It was looked at before. This was found and has been mended since:
${said(before)}

Look at that first, then at what mending it has touched: \`git diff ${from}..HEAD\`. Not at everything again.`

/** Null if somebody stopped the agent or it broke down. */
async function ask(prompt, how) {
  try {
    return await agent(given.note ? `${prompt}\n\nFor everybody in this run: ${given.note}` : prompt, { ...WITH, ...how })
  } catch (error) {
    log(`${how.label} broke down: ${error.message}`)
    return null
  }
}

const branches = []
const decided = []
const left = []

async function settle(job) {
  const isolated = { agentType: 'implementer', isolation: 'worktree' }
  const open = (why, branch = '') => {
    log(`${job.name} stays open: ${why}`)
    return { ...job, state: 'open', why, branch }
  }
  const note = work => {
    branches.push({ task: job.number, branch: work.branch, worktree: work.worktree })
    decided.push(...work.decided.map(what => ({ task: job.number, what })))
  }

  let work = { state: 'built', branch: job.branch, missing: [] }
  if (!job.branch) {
    work = await ask(toBuild(job), { label: `build:${job.name}`, phase: 'Build', schema: BUILT, ...isolated })
    if (!work) return open('Its implementer was stopped.')
    note(work)
    if (work.state !== 'built') return open(work.why)
  }

  let before = null
  for (let round = 1; ; round++) {
    const seen = await ask(toReview(job, work, before), { label: `review:${job.name} ${round}`, phase: 'Review', schema: REVIEW, agentType: 'reviewer' })
    if (!seen) return open('Its reviewer was stopped.', work.branch)
    const musts = seen.findings.filter(found => found.weight === 'must')
    // Everything is fixed once. After that only what matters keeps it from being merged.
    if (!seen.findings.length || (!musts.length && round > 1)) {
      left.push(...seen.findings, ...work.missing.map(what => ({ task: job.number, what })))
      log(`${job.name} is approved, review ${round}`)
      return { ...job, state: 'approved', branch: work.branch }
    }
    if (round === ROUNDS) return open(`This is left after ${ROUNDS} reviews:\n${said(musts)}`, work.branch)

    const fixed = await ask(toFix(job, work, seen), { label: `fix:${job.name} ${round}`, phase: 'Review', schema: FIXED, ...isolated })
    if (!fixed) return open(`Whoever was fixing it was stopped. This was found:\n${said(seen.findings)}`, work.branch)
    note(fixed)
    if (fixed.state !== 'built') return open(fixed.why, work.branch)
    before = { commit: seen.commit, findings: seen.findings, answers: fixed.answers }
    work = fixed
  }
}

// Whoever has brought a task to its end takes the next one, so no place stays empty while a slow task goes on.
async function settleAll(all) {
  const settled = []
  const waiting = all.map((_, at) => at)
  const work = async () => {
    while (waiting.length) {
      const at = waiting.shift()
      try {
        settled[at] = await settle({ ...all[at], others: all.filter((_, other) => other !== at) })
      } catch (error) {
        log(`${all[at].name} broke down: ${error.message}`)
      }
    }
  }
  await parallel(Array.from({ length: Math.min(given.atOnce || 10, all.length) }, () => work))
  return all.map((job, at) => settled[at] || { ...job, state: 'open', why: 'It broke down; the log says more.' })
}

const isApproved = job => job.state === 'approved'
const merge = ready => ask(toMerge(ready), { label: `merge ${ready.map(job => job.number).join(', ')}`, phase: 'Merge', schema: MERGED })

phase('Read')
const plan = given.plan || (await ask(toRead(), { label: 'read the module', schema: PLAN }))
if (!plan) return { stopped: 'Nobody has read the module file.' }
if (plan.problems.length) return { stopped: 'The tasks cannot start yet.', problems: plan.problems }

const jobs = plan.tasks
  .filter(task => !given.tasks || given.tasks.includes(task.number))
  .sort((one, other) => (given.tasks ? given.tasks.indexOf(one.number) - given.tasks.indexOf(other.number) : 0))
  .map(task => ({
    ...task,
    mark: `Task ${task.number}`,
    branch: (given.branches || {})[task.number] || task.branch,
    brief: `task ${task.number}, "${task.title}", of the module in \`${plan.file}\`. The brief is its section there, together with what the file says for every task.`,
  }))
log(jobs.length ? `${jobs.length} of ${plan.tasks.length} open tasks: ${jobs.map(job => `${job.number} ${job.name}${job.branch ? ' (built)' : ''}`).join(', ')}` : 'Nothing to build')

const settled = await settleAll(jobs)
const ready = settled.filter(isApproved)
const merges = given.merge !== false
let merged = merges && ready.length ? await merge(ready) : null
const inside = new Set(merged ? merged.merged : [])
const result = more => ({
  file: plan.file,
  branch: plan.branch,
  merged: [...inside],
  approved: ready.filter(job => !inside.has(job.number)).map(({ number, name, branch }) => ({ number, name, branch })),
  open: settled.filter(job => !isApproved(job)).map(({ number, name, why, branch }) => ({ number, name, why, branch })),
  decided,
  left,
  branches,
  ...more,
})
if (!merges) return result({ notTried: ['the whole, and the approved branches together, for this run merges nothing'] })
if (ready.length && (!merged || merged.stopped)) {
  return result({ stopped: merged ? merged.stopped : 'Whoever merged was stopped; look at the checkout.' })
}

// What matters is mended, and the rest is told.
const sift = found => {
  left.push(...found.filter(one => one.weight !== 'must'))
  return found.filter(one => one.weight === 'must')
}
// Only a whole module can be tried. What the tests say is mended in any case.
const isWhole = () => plan.tasks.every(task => inside.has(task.number))
let trouble = merged ? sift(merged.trouble) : []
let looked = null
for (let round = 1; ; round++) {
  if (!trouble.length) {
    if (!isWhole()) {
      log('Some tasks are not merged, so the whole is not tried yet')
      break
    }
    const found = looked ? looked.trouble : []
    const looks = await parallel(
      LOOKS.map(look => () => {
        const prompt = look.ask(merged ? merged.solved : []) + (looked ? again(found, looked.commit) : '')
        return ask(prompt, { label: `${look.name} ${round}`, phase: 'Test', schema: LOOKED, agentType: look.agentType })
      }),
    )
    const all = looks.filter(Boolean)
    const silent = LOOKS.filter((_, at) => !looks[at]).map(look => `"${look.name}": it was stopped`)
    trouble = sift(all.flatMap(look => look.trouble))
    looked = {
      commit: merged ? merged.commit : plan.commit,
      trouble,
      worked: all.flatMap(look => look.worked),
      notTried: [...all.flatMap(look => look.notTried), ...silent],
    }
    if (!trouble.length) break
  }
  if (round > ROUNDS) break

  // What belongs together is mended by one, and all of them work at the same time.
  const places = [...new Set(trouble.map(found => found.task))]
  const repairs = await settleAll(
    places.map(place => ({
      number: place,
      name: `repair-${place}`,
      mark: 'Repair',
      title: `what was wrong with ${place ? `task ${place}` : 'the whole'}`,
      brief: `a repair of the module in \`${plan.file}\`. Its tasks were merged, and this is wrong:
${said(trouble.filter(found => found.task === place))}

The cause has to be found and mended where it is, with a test that fails without that.`,
    })),
  )
  const good = repairs.filter(isApproved)
  const bad = repairs.filter(job => !isApproved(job))
  const stay = trouble.filter(found => bad.some(job => job.number === found.task))
  if (!good.length) break
  const next = await merge(good)
  if (!next || next.stopped) {
    log(`The repairs are not merged: ${next ? next.stopped : 'whoever merged was stopped'}`)
    break
  }
  next.merged.filter(Boolean).forEach(task => inside.add(task))
  merged = { ...next, solved: [...(merged ? merged.solved : []), ...next.solved] }
  trouble = [...sift(next.trouble), ...stay]
}

return result({
  trouble,
  passed: merged ? merged.passed : '',
  worked: looked ? looked.worked : [],
  notTried: looked ? looked.notTried : isWhole() ? [] : ['the whole, for some tasks are not merged'],
})
