local enabled = true

---@type PadNorm.InputPlugin
local plugin = {
    init = function(_, host)
        enabled = host.config.enabled == true
    end,
    reset = function() end,
    process = function(input, _)
        local stick = input.controls.sticks.scale
        if not enabled or not stick then return {} end

        local binding = input.bindings.scale
        local strength = binding and binding.config.strength
        local factor = type(strength) == "number" and strength / 100 or 1
        local x, y = stick.position[1], stick.position[2]
        return { sticks = { scale = { mix = "replace", position = { x * factor, y * factor } } } }
    end,
    shutdown = function() end,
}

return plugin
