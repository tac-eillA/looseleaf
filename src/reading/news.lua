return function(input)
    local feed = input.feed
    assert(feed and type(feed.items) == "table", "Expected a Hacker News feed.")
    -- Just after UTC midnight there may be no technology stories yet.
    if #feed.items == 0 then return {news = feed} end
    -- Keep just five. Equal point totals retain the original feed order.
    local stories = {}
    for _, story in ipairs(feed.items) do
        local pos = #stories + 1
        while pos > 1 and story.points > stories[pos - 1].points do
            pos = pos - 1
        end
        if pos <= 5 then
            table.insert(stories, pos, story)
            stories[6] = nil
        end
    end
    return {news = {date = feed.date, items = stories}}
end
