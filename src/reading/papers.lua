return function(input)
    local feed = input.feed
    assert(feed and feed.items and #feed.items > 0, "No computer science papers in this edition.")
    -- Reserve room for the news on the next node's 64 KiB input. Count UTF-8
    -- bytes, allowing extra space for JSON escapes, keys and array separators.
    local function text_bytes(s)
        local _, escapes = s:gsub('[\\"]', '')
        local _, controls = s:gsub('%c', '')
        return #s + escapes + controls * 5 + 3
    end

    local candidates, room = {}, 46 * 1024
    for _, paper in ipairs(feed.items) do
        local bytes = 72 + text_bytes(paper.title) + text_bytes(paper.url)
            + text_bytes(paper.category) + text_bytes(paper.summary)
        if type(paper.authors) == "table" then
            for _, name in ipairs(paper.authors) do bytes = bytes + text_bytes(name) end
        else
            bytes = bytes + text_bytes(paper.authors)
        end
        if bytes <= room then
            candidates[#candidates + 1] = paper
            room = room - bytes
            if #candidates == 64 then break end
        end
    end
    assert(#candidates > 0, "No paper fits the reading list. Shorten the abstracts.")
    return {research = {date = feed.date, items = candidates}}
end
