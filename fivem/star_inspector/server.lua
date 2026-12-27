-- No network listener, replicated token, arbitrary URLs or command execution.
local endpoint = 'http://127.0.0.1:47946'
local current
local function message(player, text)
    TriggerClientEvent('star:notice', player, text)
end

local function post(route, token, body, cb)
    PerformHttpRequest(endpoint .. route, cb, 'POST', json.encode(body), {
        ['Content-Type'] = 'application/json',
        Authorization = 'Bearer ' .. token,
    }, {followLocation = false})
end

local function finish(job, result)
    if current ~= job or job.sent then return end
    job.sent = true
    post('/result', job.token, result, function(code)
        if current ~= job then return end
        current = nil
        message(job.player, code == 200 and 'Report delivered.' or 'Report rejected or STAR offline.')
    end)
end

RegisterCommand('starinspect', function(player, args)
    if player == 0 then return end
    local action = args[1]
    if (action ~= 'inspect' and action ~= 'apply' and action ~= 'check') or
        (#args > 1 and args[2] ~= 'photo') or #args > 2 then
        return message(player, '/starinspect inspect|check|apply [photo]')
    end
    if current then return message(player, 'A test is already running.') end
    local token = GetConvar('star_inspector_token', '')
    if #token ~= 64 or not token:match('^[0-9a-f]+$') then
        return message(player, 'Set the session token in the server console.')
    end
    local photo = args[2] == 'photo'
    local job = {player = player, token = token, photo = photo}
    current = job
    SetTimeout(25000, function()
        if current == job then
            current = nil
            message(player, 'Test timed out.')
        end
    end)
    post('/next', token, {action = action, photo = photo}, function(code, body)
        if current ~= job then return end
        local ok, data = pcall(json.decode, body or '')
        if code ~= 200 or not ok or type(data) ~= 'table' or data.action ~= action or
            data.photo ~= photo or type(data.id) ~= 'string' or #data.id ~= 32 then
            current = nil
            return message(player, 'No matching job. Check STAR, action, photo option and token.')
        end
        job.id = data.id
        TriggerClientEvent('star:inspect', player, data)
    end)
end, true)

AddEventHandler('playerDropped', function()
    if current and current.player == source then current = nil end
end)

RegisterNetEvent('star:report', function(id, report)
    local job = current
    if not job or job.player ~= source or not job.id or id ~= job.id or job.done or
        not IsPlayerAceAllowed(source, 'command.starinspect') or type(report) ~= 'string' or #report > 24576 then return end
    local ok, result = pcall(json.decode, report)
    if not ok or type(result) ~= 'table' then return end
    job.done = true
    result = {id = id, status = result.status, rows = result.rows, gender = result.gender, failedPart = result.failedPart}
    if job.photo and result.status == 'ok' and GetResourceState('screenshot-basic') == 'started' then
        SetTimeout(9000, function() finish(job, result) end)
        local started = pcall(function()
            exports['screenshot-basic']:requestClientScreenshot(job.player, {encoding='png'}, function(err, uri)
                if not err and type(uri) == 'string' and #uri < 6000000 then result.image = uri end
                finish(job, result)
            end)
        end)
        if started then return end
    end
    finish(job, result)
end)

