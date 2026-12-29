--!strict
local clock = require("lib/clock")

local M = {}

function M.on_tick(state: any, dt: number)
    local t = clock.tick(dt)
    if t > 1.0 then
        mp.scene_push("scenes/level2.scene.json")
    end
end

return M
