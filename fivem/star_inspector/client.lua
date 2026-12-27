-- All collection operations are scoped to this player's current Freemode ped.
local function current(ped, prop, slot)
    local global = prop and GetPedPropIndex(ped, slot) or GetPedDrawableVariation(ped, slot)
    local info = {prop=prop, slot=slot, global=global, drawable=-1, texture=-1, collection='', textures=0}
    info.count = prop and GetNumberOfPedPropDrawableVariations(ped, slot) or GetNumberOfPedDrawableVariations(ped, slot)
    if global < 0 then return info end
    if prop then
        info.texture = GetPedPropTextureIndex(ped, slot)
        info.collection = GetPedCollectionNameFromProp(ped, slot, global)
        info.drawable = GetPedCollectionLocalIndexFromProp(ped, slot, global)
        info.textures = GetNumberOfPedPropTextureVariations(ped, slot, global)
    else
        info.texture = GetPedTextureVariation(ped, slot)
        info.collection = GetPedCollectionNameFromDrawable(ped, slot, global)
        info.drawable = GetPedCollectionLocalIndexFromDrawable(ped, slot, global)
        info.textures = GetNumberOfPedTextureVariations(ped, slot, global)
    end
    return info
end

local function resolve(ped, p)
    local s, c, d, t = p.slot, p.collection, p.drawable, p.texture
    local count, textures, global, name, localId
    if s < 0 or s > (p.prop and 12 or 11) or d < 0 or t < 0 then return nil end
    if p.prop then
        count = GetNumberOfPedCollectionPropDrawableVariations(ped, s, c)
        if d >= count then return nil end
        textures = GetNumberOfPedCollectionPropTextureVariations(ped, s, c, d)
        global = GetPedPropGlobalIndexFromCollection(ped, s, c, d)
        if global < 0 then return nil end
        name = GetPedCollectionNameFromProp(ped, s, global)
        localId = GetPedCollectionLocalIndexFromProp(ped, s, global)
    else
        count = GetNumberOfPedCollectionDrawableVariations(ped, s, c)
        if d >= count or not IsPedCollectionComponentVariationValid(ped, s, c, d, t) then return nil end
        textures = GetNumberOfPedCollectionTextureVariations(ped, s, c, d)
        global = GetPedDrawableGlobalIndexFromCollection(ped, s, c, d)
        if global < 0 then return nil end
        name = GetPedCollectionNameFromDrawable(ped, s, global)
        localId = GetPedCollectionLocalIndexFromDrawable(ped, s, global)
    end
    if t >= textures or name ~= c or localId ~= d then return nil end
    return {prop=p.prop, slot=s, global=global, drawable=d, texture=t, collection=c, count=count, textures=textures}
end

local function restore(ped, saved)
    if PlayerPedId() ~= ped then return end
    for _, row in ipairs(saved) do
        if not row.prop then
            SetPedComponentVariation(ped, row.slot, row.global, row.texture, row.palette)
        elseif row.global < 0 then
            ClearPedProp(ped, row.slot)
        else
            SetPedPropIndex(ped, row.slot, row.global, row.texture, true)
        end
    end
end

local function run(ped, job, report, saved)
    local model = GetEntityModel(ped)
    if model == GetHashKey('mp_m_freemode_01') then report.gender = 'male'
    elseif model == GetHashKey('mp_f_freemode_01') then report.gender = 'female'
    else return 'unsupported_ped' end
    local rows = {}
    if job.action == 'inspect' then
        for slot=0,11 do rows[#rows+1] = current(ped, false, slot) end
        for _, slot in ipairs({0,1,2,6,7}) do rows[#rows+1] = current(ped, true, slot) end
        report.rows = rows
        return 'ok'
    end
    if job.gender ~= report.gender then return 'wrong_gender' end
    if job.action ~= 'apply' and job.action ~= 'check' then return 'invalid_variation' end
    if #job.parts == 0 or #job.parts > 25 then return 'invalid_variation' end
    for i, p in ipairs(job.parts) do
        rows[i] = resolve(ped, p)
        if not rows[i] then report.failedPart = i; return 'invalid_variation' end
    end
    report.rows = rows
    if job.action == 'check' then return 'ok' end
    for i, p in ipairs(rows) do
        saved[i] = current(ped, p.prop, p.slot)
        if not p.prop then saved[i].palette = GetPedPaletteVariation(ped, p.slot) end
    end
    for _, p in ipairs(rows) do
        if p.prop then SetPedCollectionPropIndex(ped, p.slot, p.collection, p.drawable, p.texture, true)
        else SetPedCollectionComponentVariation(ped, p.slot, p.collection, p.drawable, p.texture, 0) end
    end
    Wait(800)
    if PlayerPedId() ~= ped or GetEntityModel(ped) ~= model then return 'model_changed' end
    for i, p in ipairs(rows) do
        local actual = current(ped, p.prop, p.slot)
        if actual.global ~= p.global or actual.texture ~= p.texture or actual.collection ~= p.collection or actual.drawable ~= p.drawable then
            report.failedPart = i
            return 'mismatch'
        end
    end
    return 'ok'
end

RegisterNetEvent('star:notice', function(msg)
    if source == 65535 then print('[STAR] ' .. msg) end
end)
RegisterNetEvent('star:inspect', function(job)
    if source ~= 65535 then return end
    local ped = PlayerPedId()
    local report, saved = {}, {}
    local ok, status = pcall(run, ped, job, report, saved)
    report.status = ok and status or 'native_error'
    if report.status ~= 'ok' and #saved > 0 and report.status ~= 'model_changed' then pcall(restore, ped, saved) end
    TriggerServerEvent('star:report', job.id, json.encode(report))
end)

