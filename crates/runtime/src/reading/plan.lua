return function(input)
    local news, research, minutes = input.news, input.research, input.minutes
    assert(news and type(news.items) == "table", "Expected a Hacker News feed.")
    assert(research and research.items and #research.items > 0, "The paper list is empty.")
    assert(type(minutes) == "number" and minutes >= 1 and minutes == math.floor(minutes),
        "Enter a positive whole number of minutes.")

    -- Count each distinct shared term once. A title match earns three points,
    -- an abstract-only match one. Feed order breaks ties, even at zero overlap.
    local stop = {}
    for word in ("about after against all also and are ask been before being between can could did does for from had has have here how into its just more most new not now one only other our out over show some than that the their them then there these they this through today under use using was were what when where which who why will with would you your"):gmatch("%w+") do
        stop[word] = true
    end
    local function words(text)
        return text:lower():gmatch("[a-z][a-z0-9]+")
    end
    local function useful(word)
        return not stop[word] and (#word >= 3 or word == "ai" or word == "ml"
            or word == "db" or word == "os" or word == "ui" or word == "ux")
    end
    local stories, topics = #news.items == 0 and news.items or {}, {}
    for i = 1, math.min(5, #news.items) do
        local story = news.items[i]
        stories[i] = story
        for word in words(story.title) do
            if useful(word) then topics[word] = topics[word] or i end
        end
    end

    local ranked = {}
    for i, paper in ipairs(research.items) do
        local row = {paper = paper, order = i, score = 0}
        local seen = {}
        local function count(text, weight)
            for word in words(text) do
                if topics[word] and not seen[word] then
                    seen[word] = true
                    row.score = row.score + weight
                    row.term = row.term or word
                end
            end
        end
        count(paper.title, 3)
        count(paper.summary, 1)
        ranked[i] = row
    end
    table.sort(ranked, function(a, b)
        if a.score == b.score then return a.order < b.order end
        return a.score > b.score
    end)

    -- Give each paper at least one minute. Weight the remaining time toward
    -- the strongest matches and distribute rounding minutes in rank order.
    local n = math.min(5, #ranked, minutes)
    local total_weight = n * (3 * n + 1) / 2
    local papers, slots, left = {}, {}, minutes
    local prompts = {
        ["cs.AI"] = "Ask which decisions the system makes and how success is measured.",
        ["cs.CR"] = "Identify the threat model and one attack it excludes.",
        ["cs.DS"] = "Find the main bound and the assumption it needs.",
        ["cs.SE"] = "Check which projects or workloads the authors studied.",
        ["cs.HC"] = "Check whose experience is represented and who is missing.",
        ["cs.LG"] = "Check the baseline and how the evaluation data were chosen.",
        ["cs.CL"] = "Check the languages and tasks used for evaluation.",
        ["cs.CV"] = "Look for a failure case and the conditions behind it.",
        ["cs.RO"] = "Check whether the evidence comes from simulation or physical trials.",
        ["cs.PL"] = "Trace one program example and note the guarantees it relies on.",
        ["cs.IR"] = "Check how relevance is defined and how ranking quality is measured.",
        ["cs.DB"] = "Check the workload and how performance changes with data size.",
        ["cs.DC"] = "Check the system assumptions and the performance trade-off."
    }
    for i = 1, n do
        local row = ranked[i]
        local paper = row.paper
        local length = 1 + math.floor((minutes - n) * (2 * n + 1 - i) / total_weight)
        left = left - length
        local question = prompts[paper.category] or "Find the main claim and one limit on its scope."
        if row.term then
            question = string.format('Compare "%s" with HN story #%d. %s',
                row.term, topics[row.term], question)
        end
        papers[i] = paper
        slots[i] = {minutes = length, title = paper.title, url = paper.url, task = question}
    end
    for i, slot in ipairs(slots) do
        if i <= left then slot.minutes = slot.minutes + 1 end
        local read = "Read the abstract."
        if slot.minutes >= 15 then
            read = "Read the abstract, method and main result."
        elseif slot.minutes >= 7 then
            read = "Read the abstract and conclusion."
        end
        slot.task = read .. " " .. slot.task
    end
    return {stories = stories, papers = papers,
        schedule = {day = news.date, edition = research.date, minutes = minutes, slots = slots}}
end
