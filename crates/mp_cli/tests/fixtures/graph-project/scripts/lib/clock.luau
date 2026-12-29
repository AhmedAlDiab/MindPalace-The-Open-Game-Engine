--!strict
local clock = {}
local elapsed = 0

function clock.tick(dt: number): number
    elapsed += dt
    return elapsed
end

return clock
