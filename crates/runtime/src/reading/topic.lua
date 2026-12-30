    if input.mode == "live" then
        assert(type(input.topic) == "table", "Use Search & run with an unwired topic and the original Enter topic node.")
        return {collection=input.topic}
    end
    assert(input.mode == "sample", "Choose sample or live for mode.")
    assert(input.topic == "How do solar panels work?", "Set mode to live to search for your own topic.")
    local items = {
        {kind="article",rank=1,title="Solar photovoltaic cell basics",url="https://www.energy.gov/cmei/systems/solar-photovoltaic-cell-basics",
         summary="A solar cell absorbs light in a semiconductor. The light gives electrons energy to move. Metal contacts collect the resulting current and carry it into a circuit."},
        {kind="article",rank=2,title="Inverters and grid services",url="https://www.energy.gov/cmei/systems/solar-integration-inverters-and-grid-services-basics",
         summary="Panels supply direct current (DC). An inverter rapidly switches its direction to produce alternating current (AC) for the grid."},
        {kind="paper",rank=1,title="Green et al. · Solar cell efficiency tables, version 64 (2024)",url="https://doi.org/10.1002/pip.3831",
         summary="Researchers compare independently measured efficiencies. Check which devices are being compared. A small cell and a complete module have separate records."},
        {kind="dataset",rank=1,title="Best research-cell efficiency chart · NLR",url="https://www.nlr.gov/pv/cell-efficiency",
         summary="The chart tracks confirmed research-cell efficiency records since 1976. Follow one material over time, then compare it with another under the same test conditions."}
    }
    for _,item in ipairs(items) do item.topic=input.topic; item.status="Offline sample" end
    return {collection={items=items}}
