-- SPDX-License-Identifier: AGPL-3.0-or-later
pcall(function()
    local g = getgenv()
    if g.saveinstance then
        return
    end
    local properties = __rk_properties

    local function escape(s)
        return (s:gsub("[%z\1-\8\11\12\14-\31]", ""):gsub('[&<>"]', { ["&"] = "&amp;", ["<"] = "&lt;", [">"] = "&gt;", ['"'] = "&quot;" }))
    end

    local function num(n)
        if n ~= n then
            return "NAN"
        elseif n == math.huge then
            return "INF"
        elseif n == -math.huge then
            return "-INF"
        end
        return string.format("%.17g", n)
    end

    local function fields(names, values)
        local out = {}
        for i, name in names do
            out[i] = "<" .. name .. ">" .. num(values[i]) .. "</" .. name .. ">"
        end
        return table.concat(out)
    end

    local encoders = {
        string = function(v) return "string", escape(v) end,
        boolean = function(v) return "bool", tostring(v) end,
        number = function(v)
            return (v % 1 == 0 and math.abs(v) < 2 ^ 31) and "int" or "double", num(v)
        end,
        Vector2 = function(v) return "Vector2", fields({ "X", "Y" }, { v.X, v.Y }) end,
        Vector3 = function(v) return "Vector3", fields({ "X", "Y", "Z" }, { v.X, v.Y, v.Z }) end,
        CFrame = function(v)
            return "CoordinateFrame",
                fields({ "X", "Y", "Z", "R00", "R01", "R02", "R10", "R11", "R12", "R20", "R21", "R22" }, { v:GetComponents() })
        end,
        Color3 = function(v) return "Color3", fields({ "R", "G", "B" }, { v.R, v.G, v.B }) end,
        UDim = function(v) return "UDim", fields({ "S", "O" }, { v.Scale, v.Offset }) end,
        UDim2 = function(v)
            return "UDim2", fields({ "XS", "XO", "YS", "YO" }, { v.X.Scale, v.X.Offset, v.Y.Scale, v.Y.Offset })
        end,
        EnumItem = function(v) return "token", tostring(v.Value) end,
        NumberRange = function(v) return "NumberRange", num(v.Min) .. " " .. num(v.Max) end,
        NumberSequence = function(v)
            local out = {}
            for _, k in v.Keypoints do
                table.insert(out, num(k.Time) .. " " .. num(k.Value) .. " " .. num(k.Envelope))
            end
            return "NumberSequence", table.concat(out, " ")
        end,
        ColorSequence = function(v)
            local out = {}
            for _, k in v.Keypoints do
                local c = k.Value
                table.insert(out, num(k.Time) .. " " .. num(c.R) .. " " .. num(c.G) .. " " .. num(c.B) .. " 0")
            end
            return "ColorSequence", table.concat(out, " ")
        end,
    }

    local renamed = { Size = "size", Shape = "shape" }

    g.saveinstance = function(object, options)
        if typeof(object) ~= "Instance" then
            options, object = object, nil
        end
        options = type(options) == "table" and options or {}
        local path = options.FileName or options.FilePath or ("place_" .. game.PlaceId)
        if not path:lower():match("%.rbxlx?$") then
            path ..= ".rbxlx"
        end

        local list, refs = {}, {}
        local function collect(inst)
            local ok, archivable = pcall(function() return inst.Archivable end)
            if not ok or not archivable then
                return
            end
            local node = { inst = inst, ref = "RBX" .. (#list + 1), children = {} }
            table.insert(list, node)
            refs[inst] = node.ref
            for _, child in inst:GetChildren() do
                local n = collect(child)
                if n then
                    table.insert(node.children, n)
                end
            end
            return node
        end
        local roots = {}
        if object and object ~= game then
            table.insert(roots, collect(object))
        end
        for _, service in (not object or object == game) and game:GetChildren() or {} do
            local ok, class = pcall(function() return service.ClassName end)
            if ok and class ~= "CoreGui" and class ~= "CorePackages" then
                local node = collect(service)
                if node then
                    table.insert(roots, node)
                end
            end
        end

        local classes = {}
        local function namesOf(inst, class)
            local names = classes[class]
            if not names then
                names = {}
                for _, name in properties(inst) do
                    if name ~= "Parent" and name ~= "BrickColor" and name ~= "Source" and name:match("^%u") then
                        table.insert(names, name)
                    end
                end
                classes[class] = names
            end
            return names
        end
        local function read(inst, name)
            return inst[name]
        end

        local out, resumed = { '<roblox version="4">' }, os.clock()
        local function emit(node)
            if os.clock() - resumed > 0.05 and coroutine.isyieldable() then
                task.wait()
                resumed = os.clock()
            end
            local inst = node.inst
            local class = inst.ClassName
            local basepart = inst:IsA("BasePart")
            table.insert(out, '<Item class="' .. class .. '" referent="' .. node.ref .. '"><Properties>')
            local names = namesOf(inst, class)
            local i = 1
            while names[i] do
                local name = names[i]
                local ok, value = pcall(read, inst, name)
                if not ok then
                    table.remove(names, i)
                else
                    i += 1
                    local kind = typeof(value)
                    local tag, body
                    if kind == "Instance" then
                        tag, body = "Ref", refs[value] or "null"
                    elseif basepart and name == "Color" then
                        local c = value
                        local argb = 0xFF000000 + math.round(c.R * 255) * 65536 + math.round(c.G * 255) * 256 + math.round(c.B * 255)
                        tag, body, name = "Color3uint8", tostring(argb), "Color3uint8"
                    elseif encoders[kind] then
                        tag, body = encoders[kind](value)
                        name = basepart and renamed[name] or name
                    end
                    if tag then
                        table.insert(out, "<" .. tag .. ' name="' .. name .. '">' .. body .. "</" .. tag .. ">")
                    end
                end
            end
            if inst:IsA("LuaSourceContainer") and options.DecompileScripts ~= false and not options.noscripts then
                local ok, source = pcall(function() return decompile(inst) end)
                if ok and type(source) == "string" then
                    table.insert(out, '<ProtectedString name="Source">' .. escape(source) .. "</ProtectedString>")
                end
            end
            table.insert(out, "</Properties>")
            for _, child in node.children do
                emit(child)
            end
            table.insert(out, "</Item>")
        end
        for _, node in roots do
            emit(node)
        end
        table.insert(out, "</roblox>")
        writefile(path, table.concat(out))
        return path
    end
end)
