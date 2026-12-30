    local sources = input.sources
    assert(#sources > 0, "No matches. Try a shorter topic or increase the source limits.")
    assert(type(input.minutes)=="number" and input.minutes>=1 and input.minutes<=60 and input.minutes==math.floor(input.minutes), "Choose 1 to 60 minutes.")
    assert(type(input.level)=="string" and input.level:match("%S"), "Enter a reading level.")
    local first = sources[1]
    local headings = {article="Key idea",paper="Research",dataset="Explore the data"}
    local sections, citations = array(), array()
    local budget = input.minutes * 2
    local beginner = input.level:lower() == "beginner"
    for i,item in ipairs(sources) do
        table.insert(citations, {title=item.title,url=item.url})
        if i <= budget then
            local detail = item.summary
            local heading = headings[item.kind]
            if first.status ~= "Offline sample" then
                heading = heading .. " · " .. item.title
                -- Prefer complete sentences over trailing partial abstracts.
                local complete = detail:match("^(.*[.!?])%s")
                if complete and #complete >= 100 and detail:sub(-#"…") == "…" then detail = complete end
                if beginner then
                    local lead = detail:match("^(.-[.!?])%s")
                    if lead and #lead >= 80 then detail = lead end
                end
            end
            if detail == "" then detail = "No summary provided. Open the source for details." end
            table.insert(sections,{heading=heading,text=detail,reference=i})
        end
    end
    local questions = {"How would you explain this topic to a friend using a sketch?",
                       "Which source supports your explanation? What remains uncertain?"}
    if not beginner then
        questions[1]="Which assumptions or measurement methods could change the conclusion?"
    elseif first.status=="Offline sample" then
        questions[1]="Where in your sketch does direct current become alternating current?"
    end
    return {brief={topic=first.topic,status=first.status,level=input.level,minutes=input.minutes,sections=sections},
            citations=citations,questions=questions}
